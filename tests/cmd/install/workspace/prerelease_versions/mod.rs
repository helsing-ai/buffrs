use std::path::Path;

use crate::{VirtualFileSystem, with_test_registry};

/// Publishes `versions` of lib-a, then adds `spec` to pkg1.
fn publish_and_add(cwd: &Path, buffrs_home: &Path, url: &str, versions: &[&str], spec: &str) {
    for version in versions {
        super::publish_leaf_lib(cwd, buffrs_home, url, "lib-a", version);
    }

    crate::cli!()
        .args(["add", "--registry", url, spec])
        .env("BUFFRS_HOME", buffrs_home)
        .current_dir(cwd.join("pkg1"))
        .assert()
        .success();
}

/// Asserts that installing lib-a at `req` locks `expected`.
fn assert_installs(versions: &[&str], req: &str, expected: &str) {
    with_test_registry(|url| {
        let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("in"));
        let buffrs_home = vfs.root().join("$HOME");
        let cwd = vfs.root();

        publish_and_add(
            &cwd,
            &buffrs_home,
            url,
            versions,
            &format!("test-repo/lib-a@{req}"),
        );

        crate::cli!()
            .arg("install")
            .env("BUFFRS_HOME", &buffrs_home)
            .current_dir(&cwd)
            .assert()
            .success();

        let lockfile = std::fs::read_to_string(cwd.join("Proto.lock")).unwrap();
        assert!(
            lockfile.contains(&format!("version = \"{expected}\"")),
            "expected lib-a {expected}, got: {lockfile}"
        );
    })
}

/// Asserts that adding lib-a without a version writes `expected` to the manifest.
fn assert_adds_latest(versions: &[&str], expected: &str) {
    with_test_registry(|url| {
        let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("in"));
        let buffrs_home = vfs.root().join("$HOME");
        let cwd = vfs.root();

        publish_and_add(&cwd, &buffrs_home, url, versions, "test-repo/lib-a");

        let manifest = std::fs::read_to_string(cwd.join("pkg1/Proto.toml")).unwrap();
        assert!(
            manifest.contains(&format!("version = \"{expected}\"")),
            "expected lib-a {expected}, got: {manifest}"
        );
    })
}

#[test]
fn exact_pin_installs_prerelease() {
    assert_installs(&["1.0.0", "1.1.0-rc.1"], "=1.1.0-rc.1", "1.1.0-rc.1");
}

#[test]
fn exact_pin_installs_prerelease_containing_hyphen() {
    assert_installs(
        &["1.0.0", "1.1.0-alphamatthew-pro0004"],
        "=1.1.0-alphamatthew-pro0004",
        "1.1.0-alphamatthew-pro0004",
    );
}

#[test]
fn prerelease_range_picks_highest_match() {
    assert_installs(
        &["1.0.0", "1.1.0-rc.1", "1.1.0-rc.2"],
        "^1.1.0-rc.1",
        "1.1.0-rc.2",
    );
}

#[test]
fn stable_range_ignores_prerelease() {
    assert_installs(&["1.0.0", "1.1.0-rc.1"], "^1.0.0", "1.0.0");
}

#[test]
fn add_without_version_prefers_stable() {
    assert_adds_latest(&["1.0.0", "1.1.0-rc.1"], "^1.0.0");
}

#[test]
fn add_without_version_falls_back_to_highest_prerelease() {
    assert_adds_latest(&["1.1.0-rc.1", "1.1.0-rc.2"], "^1.1.0-rc.2");
}
