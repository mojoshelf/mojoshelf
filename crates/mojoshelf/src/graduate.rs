//! `shelf graduate` — move a tin to Mojo Forge: write the GitHub Actions
//! workflow that publishes it there, and print the steps that need a person.

use crate::git;
use anyhow::{anyhow, bail, Context, Result};
use shelf_core::Manifest;
use std::path::Path;

/// prefix.dev trusts a repository *and* a workflow file name, so this name is
/// part of the claim.
const WORKFLOW: &str = ".github/workflows/publish.yml";
const CLAIM_URL: &str = "https://prefix.dev/channels/mojo-forge/claim";

pub fn run(name: Option<&str>, force: bool) -> Result<()> {
    let raw = std::fs::read_to_string("shelf.toml")
        .context("no shelf.toml here; run graduate from the tin's repo root")?;
    let manifest: Manifest = toml::from_str(&raw).context("could not parse shelf.toml")?;
    let pixi_raw = std::fs::read_to_string("pixi.toml")
        .context("no pixi.toml here; the tin must be a pixi package to graduate")?;
    let pixi: toml::Value = toml::from_str(&pixi_raw).context("could not parse pixi.toml")?;
    let package = Package::read(&pixi)?;
    if package.version != manifest.version {
        bail!(
            "shelf.toml says version {}, pixi.toml's [package] says {}; Forge publishes \
             the pixi.toml one, so make them agree first",
            manifest.version,
            package.version
        );
    }

    let cwd = std::env::current_dir()?;
    if !cwd.join(".git").exists() {
        bail!(
            "run graduate from the repository's root: GitHub only reads workflows there. \
             A tin in a subdirectory needs its own hand-written workflow"
        );
    }
    let origin = git::git(&cwd, &["remote", "get-url", "origin"])
        .context("no 'origin' remote; Forge trusts a GitHub repository")?;
    let repo = shelf_core::normalize_url(&crate::https_url(&origin));
    let repo = repo
        .strip_prefix("github.com/")
        .ok_or_else(|| anyhow!("origin is {origin}; this workflow needs a GitHub repository"))?;

    let forge_name = name.unwrap_or(&package.name);
    if forge_name.is_empty()
        || !forge_name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_.".contains(c))
    {
        bail!("'{forge_name}' is not a conda package name");
    }

    let path = Path::new(WORKFLOW);
    if path.exists() && !force {
        bail!("{WORKFLOW} already exists; pass --force to replace it");
    }
    let has_test = pixi.get("tasks").and_then(|t| t.get("test")).is_some();
    let text = workflow(
        &package,
        forge_name,
        &runners(&pixi, &package),
        has_test,
        Path::new("pixi.lock").exists(),
    );
    std::fs::create_dir_all(path.parent().expect("has a parent"))?;
    std::fs::write(path, text)?;

    println!("wrote {WORKFLOW}");
    if !has_test {
        println!("note: pixi.toml has no `test` task, so it publishes without testing.");
    }
    if !package.unpublished_deps.is_empty() {
        println!();
        println!(
            "warning: [package] depends on {} by git or path. A published package \
             cannot: each must be on Forge (or conda-forge) first, and pixi.toml must \
             ask for it by version.",
            package.unpublished_deps.join(", ")
        );
    }
    println!();
    println!("Next:");
    println!("  1. Commit {WORKFLOW} and merge it to the default branch.");
    println!("  2. Claim the name '{forge_name}' at {CLAIM_URL}");
    println!("     repository {repo}, workflow publish.yml");
    println!("     If conda-forge has a package of that name too, users must write");
    println!(
        "     \"{}::{forge_name}\" to get yours; --name picks another.",
        shelf_core::forge::FORGE_URL
    );
    println!(
        "  3. Publish: git tag v{0} && git push origin v{0}",
        package.version
    );
    println!("     A published version cannot be replaced; a mistake needs a new one.");
    Ok(())
}

struct Package {
    name: String,
    version: String,
    /// Mojo source, one build for every platform.
    noarch: bool,
    /// host- and run-dependencies given by git revision or path.
    unpublished_deps: Vec<String>,
}

impl Package {
    fn read(pixi: &toml::Value) -> Result<Package> {
        let package = pixi.get("package").ok_or_else(|| {
            anyhow!(
                "pixi.toml has no [package] section — make the tin pixi-consumable \
                 first (see mojoshelf.org/packaging)"
            )
        })?;
        let field = |key: &str| {
            package
                .get(key)
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .ok_or_else(|| anyhow!("pixi.toml's [package] needs a literal `{key}`"))
        };
        let mut unpublished_deps: Vec<String> = ["host-dependencies", "run-dependencies"]
            .iter()
            .filter_map(|section| package.get(section)?.as_table())
            .flatten()
            .filter(|(_, spec)| spec.get("git").is_some() || spec.get("path").is_some())
            .map(|(name, _)| name.clone())
            .collect();
        unpublished_deps.sort();
        unpublished_deps.dedup();
        Ok(Package {
            name: field("name")?,
            version: field("version")?,
            noarch: is_noarch(package),
            unpublished_deps,
        })
    }
}

/// pixi-build-mojo ships source by default from 0.3 on. Anything less certain
/// counts as compiled: an extra build is skipped by the channel, a missing one
/// leaves a platform without the package.
fn is_noarch(package: &toml::Value) -> bool {
    let Some(build) = package.get("build") else {
        return false;
    };
    let backend = |key: &str| build.get("backend")?.get(key)?.as_str();
    let format = build
        .get("config")
        .and_then(|c| c.get("pkg"))
        .and_then(|p| p.get("format"))
        .and_then(|f| f.as_str());
    backend("name") == Some("pixi-build-mojo")
        && backend("version").is_some_and(|v| {
            v.trim_start_matches(['=', '>', '~', '^', ' '])
                .starts_with("0.3")
        })
        && format.is_none_or(|f| f == "source")
}

/// GitHub runners for the workspace's platforms.
fn runners(pixi: &toml::Value, package: &Package) -> Vec<&'static str> {
    if package.noarch {
        return vec!["ubuntu-latest"];
    }
    let platforms: Vec<&str> = pixi
        .get("workspace")
        .or_else(|| pixi.get("project"))
        .and_then(|w| w.get("platforms"))
        .and_then(|p| p.as_array())
        .map(|p| p.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();
    let known: Vec<&str> = [
        ("linux-64", "ubuntu-latest"),
        ("linux-aarch64", "ubuntu-24.04-arm"),
        ("osx-arm64", "macos-latest"),
    ]
    .into_iter()
    .filter(|(platform, _)| platforms.contains(platform))
    .map(|(_, runner)| runner)
    .collect();
    if known.is_empty() {
        vec!["ubuntu-latest", "macos-latest"]
    } else {
        known
    }
}

fn workflow(
    package: &Package,
    forge_name: &str,
    runners: &[&str],
    has_test: bool,
    locked: bool,
) -> String {
    let test = if has_test {
        format!(
            "      - name: Tests\n        run: pixi run {}test\n\n",
            if locked { "--locked " } else { "" }
        )
    } else {
        String::new()
    };
    let rename = if forge_name == package.name {
        String::new()
    } else {
        RENAME
            .replace("@OLD@", &package.name)
            .replace("@NEW@", forge_name)
    };
    TEMPLATE
        .replace("@RUNNERS@", &runners.join(", "))
        .replace("@TEST@", &test)
        .replace("@RENAME@", &rename)
}

const TEMPLATE: &str = r#"name: Publish

# Builds the conda package and uploads it to Mojo Forge
# (https://forge.mojolang.org). prefix.dev trusts this repository and this
# file name, so there is no API key; renaming the file breaks publishing.
# Generated by `shelf graduate`.
on:
  push:
    tags: ["v*"]

permissions:
  contents: read
  id-token: write

jobs:
  publish:
    name: ${{ matrix.os }}
    runs-on: ${{ matrix.os }}
    strategy:
      fail-fast: false
      matrix:
        os: [@RUNNERS@]
    steps:
      - uses: actions/checkout@v4

      - uses: prefix-dev/setup-pixi@v0.10.2
        with:
          pixi-version: v0.78.0

      - name: Tag matches the package version
        env:
          TAG: ${{ github.ref_name }}
        run: |
          python3 - <<'PY'
          import os, re, sys
          package = re.split(r"(?m)^\[package\]\s*$", open("pixi.toml").read())[1]
          version = re.search(r'(?m)^version\s*=\s*"(.+?)"', package).group(1)
          tag = os.environ["TAG"]
          if tag != f"v{version}":
              sys.exit(f"tag {tag} does not match version {version} in pixi.toml")
          PY

@TEST@@RENAME@      - name: Build and publish
        run: pixi publish --target-channel https://prefix.dev/mojo-forge --generate-attestation
"#;

const RENAME: &str = r#"      # The manifest keeps the name that git dependencies on this repository use.
      - name: Use the Mojo Forge package name
        run: |
          python3 - <<'PY'
          import re
          head, package = re.split(r"(?m)^\[package\]\s*$", open("pixi.toml").read())
          package, n = re.subn(r'(?m)^name\s*=\s*"@OLD@"', 'name = "@NEW@"', package, count=1)
          assert n == 1
          open("pixi.toml", "w").write(head + "[package]\n" + package)
          PY

"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn pixi(build: &str, extra: &str) -> toml::Value {
        toml::from_str(&format!(
            "[workspace]\nplatforms = [\"osx-arm64\", \"linux-64\"]\n\
             [package]\nname = \"hashes-mojo\"\nversion = \"0.2.5\"\n\
             [package.build]\n{build}\n{extra}"
        ))
        .unwrap()
    }

    const MOJO_03: &str = "backend = { name = \"pixi-build-mojo\", version = \"0.3.*\" }";

    #[test]
    fn compiled_packages_build_on_each_platform_and_source_ones_once() {
        let source = pixi(MOJO_03, "");
        let p = Package::read(&source).unwrap();
        assert_eq!(runners(&source, &p), ["ubuntu-latest"]);

        let compiled = pixi(
            MOJO_03,
            "[package.build.config.pkg]\nformat = \"precompiled\"",
        );
        let p = Package::read(&compiled).unwrap();
        assert_eq!(runners(&compiled, &p), ["ubuntu-latest", "macos-latest"]);

        // Older or unpinned backends compile, or might.
        let old = pixi(
            "backend = { name = \"pixi-build-mojo\", version = \"0.1.*\" }",
            "",
        );
        assert!(!Package::read(&old).unwrap().noarch);
    }

    #[test]
    fn git_and_path_dependencies_are_reported() {
        let v = pixi(
            MOJO_03,
            "[package.run-dependencies]\nmojo-compiler = \"==1.3.0\"\n\
             threads-mojo = { git = \"https://github.com/x/y\", rev = \"abc\" }\n\
             shim = { path = \"shim\" }",
        );
        assert_eq!(
            Package::read(&v).unwrap().unpublished_deps,
            ["shim", "threads-mojo"]
        );
    }

    #[test]
    fn workflow_renames_and_tests_only_when_needed() {
        let p = Package::read(&pixi(MOJO_03, "")).unwrap();
        let plain = workflow(&p, "hashes-mojo", &["ubuntu-latest"], false, true);
        assert!(!plain.contains("Tests") && !plain.contains("Forge package name"));
        let full = workflow(&p, "hashes", &["ubuntu-latest"], true, true);
        assert!(full.contains("pixi run --locked test"));
        assert!(full.contains(r#"'name = "hashes"'"#));
        for text in [plain, full] {
            for left in ["@RUNNERS@", "@TEST@", "@RENAME@", "@OLD@", "@NEW@"] {
                assert!(!text.contains(left), "{left} left in:\n{text}");
            }
        }
    }
}
