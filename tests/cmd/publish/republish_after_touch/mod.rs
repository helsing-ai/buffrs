use std::{
    fs::File,
    time::{Duration, SystemTime},
};

use crate::{VirtualFileSystem, with_test_registry};

#[test]
fn fixture() {
    with_test_registry(|url| {
        let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("../lib/in"));
        let proto = vfs.root().join("proto/lib.proto");

        std::fs::write(&proto, "syntax = \"proto3\";\n\npackage lib;\n").unwrap();

        let publish = || {
            crate::cli!()
                .arg("publish")
                .arg("--registry")
                .arg(url)
                .arg("--repository")
                .arg("my-repository")
                .current_dir(vfs.root())
                .assert()
                .success()
        };

        publish().stdout(":: packaged lib@0.0.1\n:: published my-repository/lib@0.0.1\n");

        File::options()
            .write(true)
            .open(&proto)
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000))
            .unwrap();

        publish().stdout(
            ":: packaged lib@0.0.1\n:: my-repository/lib@0.0.1 is already published, skipping\n",
        );
    });
}
