//! One version for the whole project (CHANGELOG.md, docs/DECISIONS.md "Versioning"): the Rust
//! workspace and the web app carry the same number, and the changelog has a section for it.

const CARGO: &str = include_str!("../../../Cargo.toml");
const PACKAGE: &str = include_str!("../../../web/package.json");
const CHANGELOG: &str = include_str!("../../../CHANGELOG.md");

/// The first `version = "..."` / `"version": "..."` value.
fn version_in(text: &str, key: &str) -> String {
    let line = text.lines().find(|l| l.trim_start().starts_with(key)).unwrap_or_else(|| panic!("no {key}"));
    line.split('"').nth(if key.starts_with('"') { 3 } else { 1 }).unwrap().to_string()
}

#[test]
fn workspace_web_app_and_changelog_agree() {
    let cargo = version_in(CARGO, "version");
    assert_eq!(cargo, env!("CARGO_PKG_VERSION"));
    assert_eq!(version_in(PACKAGE, "\"version\""), cargo, "web/package.json");
    assert!(CHANGELOG.contains(&format!("## [{cargo}] - ")), "CHANGELOG.md has no section for {cargo}");
}

/// The release notes of the version (docs/RELEASES.md) become the text of its GitHub Release
/// (`.github/workflows/release.yml`): they must exist, be final, and link absolutely, because
/// relative links do not resolve there. 0.1.0 predates release notes.
#[test]
fn release_notes_are_ready_for_the_version() {
    let v = env!("CARGO_PKG_VERSION");
    if v == "0.1.0" {
        return;
    }
    let path = format!("{}/../../docs/releases/{v}.md", env!("CARGO_MANIFEST_DIR"));
    let notes = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{path} is missing"));
    assert_eq!(notes.lines().next(), Some(format!("# Beam {v}").as_str()), "{path}: first line, not a draft");
    for target in notes.split("](").skip(1) {
        assert!(target.starts_with("https://") || target.starts_with('#'), "{path}: relative link ]({}", target.chars().take(40).collect::<String>());
    }
}

#[test]
fn versions_are_pre_1_0_semver() {
    let v = env!("CARGO_PKG_VERSION");
    let parts: Vec<u32> = v.split('.').map(|p| p.parse().unwrap()).collect();
    assert_eq!(parts.len(), 3, "{v}");
    assert_eq!(parts[0], 0, "Beam stays 0.x until the user decides on 1.0");
}
