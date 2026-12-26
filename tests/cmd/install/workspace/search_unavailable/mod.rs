use std::{path::Path, sync::atomic::Ordering};

use crate::{VirtualFileSystem, with_searchable_test_registry};

/// Adds `spec` to pkg1.
fn add(cwd: &Path, buffrs_home: &Path, url: &str, spec: &str) {
    crate::cli!()
        .args(["add", "--registry", url, spec])
        .env("BUFFRS_HOME", buffrs_home)
        .current_dir(cwd.join("pkg1"))
        .assert()
        .success();
}

/// Runs an install that must fail and returns stderr with line wrapping removed.
fn failing_install(cwd: &Path, buffrs_home: &Path) -> String {
    let output = crate::cli!()
        .arg("install")
        .env("BUFFRS_HOME", buffrs_home)
        .current_dir(cwd)
        .output()
        .unwrap();
    assert!(!output.status.success(), "install should fail");

    String::from_utf8_lossy(&output.stderr)
        .split_whitespace()
        .filter(|word| *word != "│")
        .collect::<Vec<_>>()
        .join(" ")
}

/// Exact pins, direct or transitive, name the version to download, so nothing
/// needs to be looked up.
#[test]
fn exact_pins_install() {
    with_searchable_test_registry(|url, search| {
        let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("in"));
        let buffrs_home = vfs.root().join("$HOME");
        let cwd = vfs.root();
        search.store(false, Ordering::SeqCst);

        super::publish_leaf_lib(&cwd, &buffrs_home, url, "lib-a", "1.0.0");
        super::publish_lib_with_dep(&cwd, &buffrs_home, url, "lib-b", "1.0.0", "lib-a", "=1.0.0");
        add(&cwd, &buffrs_home, url, "test-repo/lib-b@=1.0.0");

        crate::cli!()
            .arg("install")
            .env("BUFFRS_HOME", &buffrs_home)
            .current_dir(&cwd)
            .assert()
            .success();

        for lib in ["lib-a", "lib-b"] {
            assert!(cwd.join("pkg1/proto/vendor").join(lib).exists(), "{lib}");
        }
    })
}

/// A locked range must install without a lookup even if the package isn't cached,
/// as on a fresh CI machine.
#[test]
fn locked_range_installs_with_empty_cache() {
    with_searchable_test_registry(|url, search| {
        let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("in"));
        let buffrs_home = vfs.root().join("$HOME");
        let cwd = vfs.root();

        super::publish_leaf_lib(&cwd, &buffrs_home, url, "lib-a", "1.0.0");
        add(&cwd, &buffrs_home, url, "test-repo/lib-a@^1.0.0");

        crate::cli!()
            .arg("install")
            .env("BUFFRS_HOME", &buffrs_home)
            .current_dir(&cwd)
            .assert()
            .success();

        search.store(false, Ordering::SeqCst);

        crate::cli!()
            .arg("install")
            .env("BUFFRS_HOME", cwd.join("fresh-home"))
            .current_dir(&cwd)
            .assert()
            .success();
    })
}

#[test]
fn missing_exact_version_is_reported() {
    with_searchable_test_registry(|url, search| {
        let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("in"));
        let buffrs_home = vfs.root().join("$HOME");
        let cwd = vfs.root();
        search.store(false, Ordering::SeqCst);

        super::publish_leaf_lib(&cwd, &buffrs_home, url, "lib-a", "1.0.0");
        add(&cwd, &buffrs_home, url, "test-repo/lib-a@=9.9.9");

        let stderr = failing_install(&cwd, &buffrs_home);
        assert!(
            stderr.contains("version 9.9.9 of") && stderr.contains("was not found"),
            "{stderr}"
        );
    })
}

#[test]
fn conflicting_exact_pins_are_reported() {
    with_searchable_test_registry(|url, search| {
        let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("in"));
        let buffrs_home = vfs.root().join("$HOME");
        let cwd = vfs.root();
        search.store(false, Ordering::SeqCst);

        for version in ["1.0.0", "1.1.0"] {
            super::publish_leaf_lib(&cwd, &buffrs_home, url, "lib-a", version);
        }
        super::publish_lib_with_dep(&cwd, &buffrs_home, url, "lib-x", "1.0.0", "lib-a", "=1.0.0");
        super::publish_lib_with_dep(&cwd, &buffrs_home, url, "lib-y", "1.0.0", "lib-a", "=1.1.0");
        for lib in ["lib-x", "lib-y"] {
            add(&cwd, &buffrs_home, url, &format!("test-repo/{lib}@=1.0.0"));
        }

        let stderr = failing_install(&cwd, &buffrs_home);
        assert!(
            stderr.contains("satisfies all requirements: [=1.0.0, =1.1.0]"),
            "{stderr}"
        );
        assert!(
            !stderr.contains("available versions"),
            "the versions were never listed: {stderr}"
        );
    })
}
