use std::{
    fs::File,
    path::Path,
    time::{Duration, SystemTime},
};

use crate::VirtualFileSystem;

const PAST: Duration = Duration::from_secs(1_000_000_000);

fn mtime(path: &Path) -> SystemTime {
    std::fs::metadata(path).unwrap().modified().unwrap()
}

fn set_mtime(path: &Path, mtime: SystemTime) {
    File::open(path).unwrap().set_modified(mtime).unwrap();
}

fn install(vfs: &VirtualFileSystem, args: &[&str]) {
    crate::cli!()
        .arg("install")
        .args(args)
        .current_dir(vfs.root())
        .assert()
        .success();
}

#[test]
fn stamps_new_and_changed_files_only() {
    let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("../local/in"));
    let source = vfs.root().join("some-local-api/proto/local.proto");
    let vendored = vfs.root().join("proto/vendor/some-local-api/local.proto");
    let before = SystemTime::now();

    install(&vfs, &["--preserve-local-mtime=false"]);

    assert!(mtime(&vendored) >= before, "new file was not stamped");

    let past = SystemTime::UNIX_EPOCH + PAST;
    set_mtime(&vendored, past);

    install(&vfs, &["--preserve-local-mtime=false"]);

    assert_eq!(mtime(&vendored), past, "unchanged file was restamped");

    std::fs::write(&source, "syntax = \"proto3\";\n\npackage changed;\n").unwrap();

    install(&vfs, &["--preserve-local-mtime=false"]);

    assert!(mtime(&vendored) > past, "changed file was not stamped");
}

#[test]
fn disabled_keeps_package_mtime() {
    let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("../local/in"));
    let source = vfs.root().join("some-local-api/proto/local.proto");
    let vendored = vfs.root().join("proto/vendor/some-local-api/local.proto");

    let past = SystemTime::UNIX_EPOCH + PAST;
    set_mtime(&source, past);

    install(&vfs, &["--set-mtime=false"]);

    assert_eq!(mtime(&vendored), past);
}
