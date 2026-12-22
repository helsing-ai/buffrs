use std::time::{Duration, SystemTime};

use assert_cmd::assert::Assert;

use crate::{VirtualFileSystem, utils::set_mtime, with_test_registry};

/// Publishes the same sources twice, changing only their mtime in between.
fn republish(args: &[&str]) -> Assert {
    let mut result = None;

    with_test_registry(|url| {
        let vfs = VirtualFileSystem::empty();
        let proto = vfs.root().join("proto/units.proto");

        crate::cli!()
            .args(["init", "--lib", "units"])
            .current_dir(vfs.root())
            .assert()
            .success();

        std::fs::write(&proto, "syntax = \"proto3\";\n\npackage units;\n").unwrap();

        let publish = || {
            crate::cli!()
                .args(["publish", "--registry", url, "--repository", "physics"])
                .args(args)
                .current_dir(vfs.root())
                .assert()
        };

        publish().success();

        set_mtime(
            &proto,
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000),
        );

        result = Some(publish());
    });

    result.unwrap()
}

#[test]
fn ignores_mtime_by_default() {
    for args in [&[][..], &["--preserve-mtime=false"]] {
        republish(args).success().stdout(
            ":: packaged units@0.1.0\n:: physics/units@0.1.0 is already published, skipping\n",
        );
    }
}

#[test]
fn preserves_mtime_on_request() {
    for args in [["--preserve-mtime"], ["--preserve-mtime=true"]] {
        let assert = republish(&args).failure();
        let stdout = String::from_utf8_lossy(&assert.get_output().stdout);

        assert!(stdout.contains("hash mismatch"), "{stdout}");
    }
}
