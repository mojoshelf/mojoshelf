# Operations

Running the mojoshelf Worker: secrets, deploys, migrations, and what to check
when the registry stops updating itself.

Everything here runs from `crates/shelf-worker` unless stated otherwise, and
assumes `wrangler` is authenticated for the account that owns `mojoshelf.org`.

## GITHUB_TOKEN

The sync cron calls the GitHub API to refresh each tin's stars, forks and
commit counts, which feed the interestingness score the tin list is ranked by.
Without a working token the refresh silently falls behind: a Worker has no
dedicated egress IP, so unauthenticated calls share one address with every
other tenant on it and the anonymous 60/hr budget is generally already spent.

### Generate the token

**Fine-grained** (github.com/settings/personal-access-tokens/new):

- **Expiration: 366 days or less.** Some orgs refuse longer-lived
  fine-grained tokens by policy and answer `403` to every request, including
  ones for their public repos. `labelrefinery` is one of them.
- Resource owner: your own account.
- Repository access: **Public repositories** — the registry only ever reads
  public metadata.
- Permissions: none beyond the read-only public access that setting implies.

**Classic** (github.com/settings/tokens/new) also works: tick `public_repo`
and nothing else. Classic tokens are not subject to the fine-grained lifetime
policies, at the cost of being coarser.

### Save it to the Worker

```sh
cd crates/shelf-worker
npx wrangler secret put GITHUB_TOKEN
# paste the token at the prompt; it is never echoed or stored in the repo
```

The secret takes effect immediately — no redeploy needed. Confirm it landed:

```sh
npx wrangler secret list
```

That lists names only, never values. To confirm the token actually *works*,
trigger a sync (below) and check that `liveliness` reports a count rather than
an error.

### The other secrets

| secret | used for |
|---|---|
| `GITHUB_TOKEN` | GitHub API reads for the liveliness refresh and cards |
| `GITHUB_CLIENT_SECRET` | GitHub OAuth sign-in on `/authors` |
| `SESSION_SECRET` | signing author session cookies |
| `GITHUB_DISPATCH_TOKEN` | triggering a `tin-smoke` run when a tin is published |

`GITHUB_DISPATCH_TOKEN` is separate from `GITHUB_TOKEN` on purpose: this one
needs **Actions: read and write** on `mojoshelf/mojoshelf`, while the read
token only ever sees public metadata. Keeping them apart leaves the
widely-used one powerless. Create a fine-grained PAT (again, lifetime ≤ 366
days), resource owner `mojoshelf`, only this repository, `Actions: read and
write`, then:

```sh
npx wrangler secret put GITHUB_DISPATCH_TOKEN
```

Without it, publishing still works and simply logs that it skipped the
dispatch — verification then waits for the weekly sweep, as it used to.

The PostHog project key is not a secret and not a var: it is
`html::POSTHOG_KEY`, a constant in the source, because it is a public
client-side key that ships in the HTML of every page anyway. Changing it means
editing `crates/shelf-worker/src/html.rs` and redeploying. Setting it to
anything not beginning with `phc_` omits the browser snippet entirely.

## CI

`.github/workflows/ci.yml` runs on every push to `main` and every pull
request: `cargo test --workspace`, and a `cargo check` of the Worker for
`wasm32-unknown-unknown`.

Both halves matter. The Worker ships as a cdylib for wasm32, and that build
never compiles `#[cfg(test)]` code — so a broken test fixture is invisible to
it, which is how two of them survived several deploys. The wasm check is
equally necessary the other way round: the host build of the Worker is not the
artefact that gets deployed.

`cargo fmt --all --check` runs too, on default rustfmt settings — the
workspace has no `rustfmt.toml`. Run `cargo fmt --all` before pushing; a
formatting failure in CI means exactly that and nothing more.

## Deploying

```sh
rustup target add wasm32-unknown-unknown   # once
cargo install worker-build                 # once; wrangler shells out to it
cd crates/shelf-worker && npx wrangler deploy
```

`npx wrangler deploy` publishes whatever is in your working tree, so commit
first if you want the deployed Worker to match a commit. CI only deploys on
`cli-v*` tags (migrations first, then the Worker), so pushing to `main` does
not deploy.

### Migrations come first

`wrangler deploy` does **not** run D1 migrations. Deploying code that selects a
column the database does not have yet takes the whole site down, so when a
change adds a migration:

```sh
npx wrangler d1 migrations list mojoshelf --remote    # what is pending
npx wrangler d1 migrations apply mojoshelf --remote   # apply it
npx wrangler deploy                                   # then deploy
```

Rolling back is the reverse: deploy the older Worker first, then reverse the
migration by hand, since `migrations apply` only moves forwards.

## Releasing the CLI

Bump the version in `crates/mojoshelf/Cargo.toml`, `Cargo.lock`
(`cargo update -p mojoshelf`), `pixi.toml` and `recipe.yaml`, and open a PR
titled "Release CLI X.Y.Z". After it merges, tag the merge commit and push the
tag, which runs `release-cli` (it builds the package and commits the channel to
`main`):

```sh
git checkout main && git pull --ff-only
git tag cli-vX.Y.Z && git push origin cli-vX.Y.Z
```

The workflow then applies any pending D1 migrations and deploys the Worker, so
mojoshelf.org serves the new channel when it finishes. It fails, rather than
skipping the deploy, if the repo's `CLOUDFLARE_API_TOKEN` secret is missing.

Verify with `pixi global update mojoshelf && shelf --version`.

## The sync cron

`crons: ["23 */6 * * *"]` — 00:23, 06:23, 12:23 and 18:23 UTC. Each run
mirrors the modular-community channel, enriches channel tins, refreshes
liveliness for `LIVELINESS_BATCH` (10) repos and rebuilds `CARD_BATCH` (4)
agent cards. The batches are small to stay inside the Workers subrequest cap,
so a full pass over the registry takes a day or so.

Trigger one by hand with any valid publish token — it is idempotent, and the
response carries the per-phase result, which is the fastest way to see what is
wrong:

```sh
curl -s -X POST https://mojoshelf.org/api/sync-channel \
  -H "Authorization: Bearer $SHELF_TOKEN"
```

```json
{"ok":true,"result":"mirrored 43 channel packages, pruned 0, enriched 0, liveliness 10, cards 4"}
```

A phase that fails reports `liveliness ERROR: …` there and files a
`SyncPhaseError` in PostHog Error Tracking, tagged with the phase. The other
phases still run: one broken phase does not stop the sync.

## Verification badges

`/badge/<tin>.svg` and `/badge/<tin>/nightly.svg` render from the tin's
verification record. No record yet means a grey "not verified" — the badge is
reporting honestly, not failing.

Records are written by the `tin-smoke` workflow: weekly on Mondays at 06:17
UTC, and on publish, which dispatches a run scoped to the tin just published,
at most once per tin per day. To force one by hand:

```sh
gh workflow run tin-smoke.yml --repo mojoshelf/mojoshelf -f only=<tin>
```

Omit `only` to sweep every tin, which is 3 platforms × 2 channels each and
takes a while. Note `only` takes the **tin** name as the registry knows it
(`iceberg-rs-mojo`), not the repository name (`iceberg-rs.mojo`); a mismatch
runs jobs that report nothing.

A sweep goes out in chunks of 40 tins (`tin-smoke-chunk.yml`), because one
matrix stops at 256 jobs. A tin that fails to build shows as a failed job
inside the run and on its tin page, but does not fail the run. A red
`tin-smoke` run therefore means the sweep itself broke: the registry listed no
tins, or some tins ended without a result (the `report` job names them).

Each result records the run it came from, so the tin page links "run log"
straight to it. Verifications made before that was recorded link to the
workflow history instead, since a workflow cannot be filtered per tin from a
URL.

## Publish-time manifest check

`/api/publish` fetches the tin's `pixi.toml` (or `mojoproject.toml`) at the
commit being published and rejects it with 400 if any dependency is declared
by a path leaving the repository — `{ path = "../sibling" }`. Such a tin
resolves in its author's checkout and nowhere else, and pixi offers no
equivalent of Cargo's `{ path = "..", version = ".." }` fallback: an entry is
exactly one of path, git, url or version, and "every source dependency of a
published package has to opt in as well". Declare siblings as git
dependencies pinned to a commit instead.

Paths *inside* the repo are fine and stay accepted — a tin's own FFI shim at
`{ path = "shim" }` is the normal case. If the manifest cannot be fetched or
parsed the publish proceeds: the check refuses a tin on evidence, never on the
absence of it.

## When scores or activity stop updating

The tin list ranks by a cached `score`, computed from stars, forks and commit
counts when liveliness is refreshed. Tins never refreshed have no score and
sort last, and the list heading falls back to plain "Tins" rather than
claiming a ranking it does not have.

Check how stale the data is:

```sh
npx wrangler d1 execute mojoshelf --remote --command \
  "SELECT COUNT(*) AS total, SUM(liveliness_at IS NULL) AS never_refreshed, \
          SUM(score IS NOT NULL) AS scored, MAX(liveliness_at) AS newest FROM tins"
```

`newest` should be within a few hours. If it is days old, run a manual sync and
read the `liveliness` field:

- **`github refused the token for …: 403: {"message":"The '<org>' organization
  forbids access via a fine-grained personal access tokens if the token's
  lifetime is greater than 366 days…"}`** — reissue `GITHUB_TOKEN` with a
  shorter lifetime, per the section above.
- **`403: {"message":"API rate limit exceeded for <ip>"}`** on the anonymous
  retry — the token was refused and the unauthenticated fallback is throttled
  on the shared Worker egress IP. Same fix: a token the org accepts.
- **`all N repos failed`** — nothing in the batch was readable, which is a
  configuration problem rather than a quiet day.
- **a count, but scores stay 0** — the refresh is working and simply has not
  reached every tin yet, at 10 per run. Run the sync repeatedly to hurry it.

Repos that cannot be read are stamped anyway so they move to the back of the
queue. Without that, unreadable repos keep a NULL `liveliness_at`, the stale
queue puts NULL first, and they sit at the head of every batch starving every
other tin — which is what froze the refresh for two days in August 2026.

## Error tracking

Worker errors go to PostHog as `$exception` events: `WorkerError` for a failed
request (with the route), `SyncPhaseError` for a sync phase, `ChannelSyncError`
for a cron that fails outright. There is no stack trace — a wasm Worker has no
unwinder — so `Located::at()` records the file and line of the `?` that failed
and reports it as the exception's single frame.

Live logs, when a run needs watching as it happens:

```sh
npx wrangler tail
```
