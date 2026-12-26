use crate::{VirtualFileSystem, with_test_registry};

/// A workspace install must reject a download that differs from the digest in `Proto.lock`.
#[test]
fn fixture() {
    with_test_registry(|url| {
        let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("in"));
        let cwd = vfs.root();

        crate::cmd::install::assert_replaced_artifact_is_rejected(url, &cwd, &cwd.join("pkg1"));
    });
}
