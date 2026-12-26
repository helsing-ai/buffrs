use crate::{VirtualFileSystem, with_test_registry};

/// A package must not be fetched from a source that only a dropped dependency
/// asked for.
///
///   lib-a@1.5.0 -> repo-a/lib-x     lib-a@1.2.0 -> (nothing)
///   lib-b@1.0.0 -> repo-b/lib-x     mid@1.0.0   -> lib-a ~1.2.0
///   pkg1        -> lib-a ^1.0.0, lib-b =1.0.0, mid =1.0.0
///
/// lib-a resolves to 1.5.0 first, so lib-x is first requested from repo-a. mid then
/// lowers lib-a to 1.2.0, which leaves lib-b's repo-b as the only source for lib-x.
/// Only the lib-x in repo-a depends on `extra`, so `extra` must be dropped too.
#[test]
fn fixture() {
    with_test_registry(|url| {
        let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("in"));
        let buffrs_home = vfs.root().join("$HOME");
        let cwd = vfs.root();

        for (repository, name, version, dependency) in [
            ("test-repo", "extra", "1.0.0", None),
            ("repo-a", "lib-x", "1.0.0", Some("test-repo/extra@=1.0.0")),
            ("repo-b", "lib-x", "1.0.0", None),
            ("test-repo", "lib-a", "1.5.0", Some("repo-a/lib-x@=1.0.0")),
            ("test-repo", "lib-a", "1.2.0", None),
            ("test-repo", "lib-b", "1.0.0", Some("repo-b/lib-x@=1.0.0")),
            ("test-repo", "mid", "1.0.0", Some("test-repo/lib-a@~1.2.0")),
        ] {
            super::publish_lib(
                &cwd,
                &buffrs_home,
                url,
                repository,
                name,
                version,
                dependency,
            );
        }

        for spec in [
            "test-repo/lib-a@^1.0.0",
            "test-repo/lib-b@=1.0.0",
            "test-repo/mid@=1.0.0",
        ] {
            crate::cli!()
                .args(["add", "--registry", url, spec])
                .env("BUFFRS_HOME", &buffrs_home)
                .current_dir(cwd.join("pkg1"))
                .assert()
                .success();
        }

        crate::cli!()
            .arg("install")
            .env("BUFFRS_HOME", &buffrs_home)
            .current_dir(&cwd)
            .assert()
            .success();

        let lockfile = std::fs::read_to_string(cwd.join("Proto.lock")).unwrap();
        let lib_x = lockfile
            .split("[[packages]]")
            .find(|s| s.contains("name = \"lib-x\""))
            .expect("lib-x in lockfile");

        assert!(
            lib_x.contains("repository = \"repo-b\""),
            "lib-x must come from the only source still requested, got: {lib_x}"
        );
        assert!(
            !lockfile.contains("name = \"extra\""),
            "extra is only needed by the lib-x in repo-a: {lockfile}"
        );
    })
}
