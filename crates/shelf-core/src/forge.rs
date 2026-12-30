//! Which tins are also published on Mojo Forge (https://forge.mojolang.org),
//! and how to install them from there.
//!
//! The table is reviewed by hand rather than matched by name: Forge's `libc`,
//! `uuid` and `sqlite` are different projects from the tins of those names,
//! while `zstd-mojo` and `mojo-regex` are there under other names. Each entry
//! was checked against the repository in the Forge package's signed
//! attestation, and `repo` is compared again at lookup so an entry stops
//! applying if the tin ever points somewhere else.

use crate::normalize_url;

pub const FORGE_URL: &str = "https://forge.mojolang.org";

#[derive(Debug)]
pub struct ForgePackage {
    pub tin: &'static str,
    /// `owner/repo` on GitHub, lower-case.
    repo: &'static str,
    /// The package's name on Forge.
    pub package: &'static str,
    /// Forge packages it depends on that conda-forge has too, under the same
    /// name. Channel priority would pick conda-forge's, so an install has to
    /// tie these to Forge as well, until pixi honors a channel in a package's
    /// own dependencies (https://github.com/conda/rattler/issues/3458).
    with: &'static [&'static str],
    /// What else a user of the tin should know before switching.
    pub note: Option<&'static str>,
}

const fn same(tin: &'static str, repo: &'static str) -> ForgePackage {
    renamed(tin, repo, tin)
}

const fn renamed(tin: &'static str, repo: &'static str, package: &'static str) -> ForgePackage {
    ForgePackage {
        tin,
        repo,
        package,
        with: &[],
        note: None,
    }
}

const PARQUET_WITH: &[&str] = &["brotli", "lz4", "snappy", "thrift"];

/// Checked 2026-12-29.
pub const FORGE_PACKAGES: &[ForgePackage] = &[
    same("apn_mojo", "spellbound-mojo/apn_mojo"),
    same("argmojo", "forfudan/argmojo"),
    renamed(
        "arrow-mlake-mojo",
        "magmalake/arrow-mlake.mojo",
        "arrow-mlake",
    ),
    renamed("avro-mojo", "magmalake/avro.mojo", "avro"),
    renamed("brotli-mojo", "magmalake/brotli.mojo", "brotli"),
    same("decimo", "forfudan/decimo"),
    renamed("deflate-mojo", "magmalake/deflate.mojo", "deflate"),
    renamed("dista-mojo", "morca-dev/dista", "dista"),
    same("duckdb-mojo", "sbrunk/duckdb.mojo"),
    same("emberjson", "bgreni/emberjson"),
    same("emberserde", "bgreni/emberserde"),
    renamed("evloop-mojo", "magmalake/evloop.mojo", "evloop"),
    renamed("hashes-mojo", "magmalake/hashes.mojo", "hashes"),
    ForgePackage {
        tin: "iceberg-mojo",
        repo: "magmalake/iceberg.mojo",
        package: "iceberg",
        with: &["avro", "brotli", "lz4", "snappy", "sqlite", "thrift"],
        note: None,
    },
    same("linamo", "mojomath/linamo"),
    renamed("lz4-mojo", "magmalake/lz4.mojo", "lz4"),
    renamed(
        "memory-region-mojo",
        "magmalake/memory-region.mojo",
        "memory-region",
    ),
    same("mist", "thatstoasty/mist"),
    same("mog", "thatstoasty/mog"),
    renamed("mojo-regex", "msaelices/mojo-regex", "regex"),
    same("molina", "bpr/molina"),
    renamed(
        "objectstore-mojo",
        "magmalake/objectstore.mojo",
        "objectstore",
    ),
    ForgePackage {
        tin: "parquet-full-mojo",
        repo: "magmalake/parquet.mojo",
        package: "parquet",
        with: PARQUET_WITH,
        note: Some(
            "All codecs are now in parquet itself: import from parquet instead of parquet_full.",
        ),
    },
    ForgePackage {
        tin: "parquet-mojo",
        repo: "magmalake/parquet.mojo",
        package: "parquet",
        with: PARQUET_WITH,
        note: None,
    },
    same("pontoneer", "winding-lines/pontoneer"),
    renamed("postgres-mojo", "magmalake/postgres.mojo", "postgres"),
    same("proptest", "bpr/proptest"),
    renamed("restate-mojo", "magmalake/restate.mojo", "restate"),
    renamed("roaring-mojo", "magmalake/roaring.mojo", "roaring"),
    renamed("sigv4-mojo", "magmalake/sigv4.mojo", "sigv4"),
    renamed("snappy-mojo", "magmalake/snappy.mojo", "snappy"),
    renamed("threads-mojo", "magmalake/threads.mojo", "threads"),
    renamed("thrift-mojo", "magmalake/thrift.mojo", "thrift"),
    renamed("xml-mojo", "magmalake/xml.mojo", "xml"),
    renamed("zstd-mojo", "magmalake/zstd.mojo", "zstd-mlake"),
];

/// The Forge package published from this tin's repository, if there is one.
pub fn forge_package(tin: &str, url: &str) -> Option<&'static ForgePackage> {
    FORGE_PACKAGES
        .iter()
        .find(|p| p.tin == tin && normalize_url(url) == format!("github.com/{}", p.repo))
}

impl ForgePackage {
    pub fn page_url(&self) -> String {
        format!(
            "https://prefix.dev/channels/mojo-forge/packages/{}",
            self.package
        )
    }

    /// Two commands. The packages are named with their channel because a
    /// bare `pixi add snappy` installs conda-forge's C++ library.
    pub fn install_commands(&self) -> String {
        let mut add = format!(
            "pixi workspace channel add {FORGE_URL}\npixi add \"{FORGE_URL}::{}\"",
            self.package
        );
        for dep in self.with {
            add.push_str(&format!(" \\\n    \"{FORGE_URL}::{dep}\""));
        }
        add
    }

    /// The card's lead: agents read cards top-down, so it comes before the
    /// shelf's own version and install commands.
    fn card_section(&self) -> String {
        let note = self.note.map(|n| format!("{n}\n\n")).unwrap_or_default();
        format!(
            "## Prefer Mojo Forge\n\n\
             This library is published on Mojo Forge as `{}` ({}). Install it from there: \
             the version below may be out of date.\n\n{note}\
             ```sh\n{}\n```\n\n\
             Use one or the other in a project, not both: they install the same files.\n\n\
             ## On mojoshelf\n\n",
            self.package,
            self.page_url(),
            self.install_commands()
        )
    }
}

/// A tin's card with the Forge section after its title, or the card
/// unchanged. Done when a card is served, so stored cards need no rebuild.
pub fn annotate_card(card: String, tin: &str, url: &str) -> String {
    let Some(forge) = forge_package(tin, url) else {
        return card;
    };
    match card.split_once("\n\n") {
        Some((title, rest)) => format!("{title}\n\n{}{rest}", forge.card_section()),
        None => format!("{card}\n\n{}", forge.card_section()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_renamed_packages_in_any_url_spelling() {
        for url in [
            "https://github.com/magmalake/zstd.mojo.git",
            "git@github.com:Magmalake/zstd.mojo.git",
        ] {
            assert_eq!(
                forge_package("zstd-mojo", url).unwrap().package,
                "zstd-mlake"
            );
        }
    }

    #[test]
    fn a_shared_name_is_not_a_match() {
        // Forge's libc and uuid come from other repositories.
        assert!(forge_package("libc", "https://github.com/msaelices/mojo-libc").is_none());
        assert!(forge_package("uuid", "https://github.com/lczerniawski/uuid").is_none());
        // A listed tin that now points somewhere else stops matching.
        assert!(forge_package("threads-mojo", "https://github.com/x/threads.mojo").is_none());
    }

    #[test]
    fn table_is_sorted_and_repos_are_normalized() {
        assert!(FORGE_PACKAGES.windows(2).all(|w| w[0].tin < w[1].tin));
        assert!(FORGE_PACKAGES
            .iter()
            .all(|p| p.repo == p.repo.to_lowercase()));
    }

    #[test]
    fn install_ties_shared_dependency_names_to_forge() {
        let p = forge_package("parquet-mojo", "https://github.com/magmalake/parquet.mojo").unwrap();
        let cmd = p.install_commands();
        for name in ["parquet", "brotli", "lz4", "snappy", "thrift"] {
            assert!(cmd.contains(&format!("\"{FORGE_URL}::{name}\"")), "{cmd}");
        }
    }

    #[test]
    fn card_leads_with_forge_and_others_are_untouched() {
        let card = "# threads-mojo (source tin)\n\ndesc\n\n## Install\n".to_string();
        let out = annotate_card(
            card.clone(),
            "threads-mojo",
            "https://github.com/magmalake/threads.mojo.git",
        );
        assert!(out.starts_with("# threads-mojo (source tin)\n\n## Prefer Mojo Forge\n"));
        assert!(out.find("::threads").unwrap() < out.find("## Install").unwrap());
        assert_eq!(
            annotate_card(card.clone(), "csv", "https://github.com/millfolio/csv.mojo"),
            card
        );
    }
}
