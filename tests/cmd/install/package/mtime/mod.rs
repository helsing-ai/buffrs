use std::time::{Duration, SystemTime};

use crate::{
    VirtualFileSystem,
    utils::{mtime, set_mtime},
    with_test_registry,
};

/// An mtime which is clearly distinguishable from the time of installation.
fn past() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)
}

fn assert_recent(mtime: SystemTime) {
    let age = mtime.elapsed().unwrap_or_default();

    assert!(age < Duration::from_secs(3600), "mtime is {age:?} old");
}

#[test]
fn remote() {
    with_test_registry(|url| {
        let vfs = VirtualFileSystem::empty();
        let buffrs_home = vfs.root().join("$HOME");
        let lib = vfs.root().join("units");
        let api = vfs.root().join("sensor-api");
        let vendored = api.join("proto/vendor/units/units.proto");

        let run = |cwd, args: &[&str]| {
            crate::cli!()
                .args(args)
                .env("BUFFRS_HOME", &buffrs_home)
                .current_dir(cwd)
                .assert()
                .success();
        };

        std::fs::create_dir(&lib).unwrap();
        std::fs::create_dir(&api).unwrap();

        run(&lib, &["init", "--lib", "units"]);

        let source = lib.join("proto/units.proto");
        std::fs::write(&source, "syntax = \"proto3\";\n\npackage units;\n").unwrap();
        set_mtime(&source, past());

        run(
            &lib,
            &[
                "publish",
                "--preserve-mtime",
                "--registry",
                url,
                "--repository",
                "physics",
            ],
        );

        run(&api, &["init", "--api", "sensor-api"]);
        run(&api, &["add", "--registry", url, "physics/units@=0.1.0"]);

        run(&api, &["install", "--set-mtime=false"]);
        assert_eq!(mtime(&vendored), past());

        // reinstalling bumps the mtime
        run(&api, &["install"]);
        assert_recent(mtime(&vendored));
    });
}

#[test]
fn local() {
    let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("../local/in"));
    let source = vfs.root().join("some-local-api/proto/local.proto");
    let vendored = vfs.root().join("proto/vendor/some-local-api/local.proto");

    let install = |args: &[&str]| {
        crate::cli!()
            .arg("install")
            .args(args)
            .current_dir(vfs.root())
            .assert()
            .success();

        mtime(&vendored)
    };

    set_mtime(&source, past());

    assert_eq!(install(&[]), past());
    assert_eq!(install(&["--set-mtime=false"]), past());
    assert_recent(install(&["--preserve-local-mtime=false"]));

    // neither the source nor the installation time is recorded
    assert!(install(&["--preserve-local-mtime=false", "--set-mtime=false"]) < past());
}
