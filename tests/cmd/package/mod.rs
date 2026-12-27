use crate::VirtualFileSystem;

#[test]
fn fixture() {
    let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("in"));

    crate::cli!()
        .arg("package")
        .current_dir(vfs.root())
        .assert()
        .success()
        .stdout(include_str!("stdout.log"))
        .stderr(include_str!("stderr.log"));

    vfs.verify_against(crate::parent_directory!().join("out"));
}

#[test]
fn workspace_packages_all_members_and_supports_package_filter() {
    let vfs = VirtualFileSystem::empty();
    let root = vfs.root();

    std::fs::write(
        root.join("Proto.toml"),
        "[workspace]\nmembers = [\"packages/alpha\", \"packages/beta\", \"packages/consumer\"]\n",
    )
    .unwrap();

    for name in ["alpha", "beta"] {
        let dir = root.join("packages").join(name);
        std::fs::create_dir_all(dir.join("proto")).unwrap();
        std::fs::write(
            dir.join("Proto.toml"),
            format!(
                "edition = \"0.13\"\n\n[package]\ntype = \"lib\"\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[dependencies]\n"
            ),
        )
        .unwrap();
        std::fs::write(
            dir.join("proto").join(format!("{name}.proto")),
            format!("syntax = \"proto3\";\npackage {name};\nmessage Foo {{ string bar = 1; }}\n"),
        )
        .unwrap();
    }

    // Dependency-only workspace member without a [package] section should be skipped cleanly.
    let consumer = root.join("packages/consumer");
    std::fs::create_dir_all(consumer.join("proto")).unwrap();
    std::fs::write(
        consumer.join("Proto.toml"),
        "edition = \"0.13\"\n\n[dependencies]\n",
    )
    .unwrap();

    // Dry run succeeds without writing tarballs.
    crate::cli!()
        .args(["package", "--dry-run"])
        .current_dir(&root)
        .assert()
        .success();
    assert!(!root.join("alpha-0.1.0.tgz").exists());
    assert!(!root.join("beta-0.1.0.tgz").exists());

    // Packaging the whole workspace into a custom output directory writes both tarballs.
    let dist_all = root.join("dist-all");
    std::fs::create_dir_all(&dist_all).unwrap();
    crate::cli!()
        .args(["package", "--output-directory", "dist-all"])
        .current_dir(&root)
        .assert()
        .success();
    assert!(dist_all.join("alpha-0.1.0.tgz").exists());
    assert!(dist_all.join("beta-0.1.0.tgz").exists());

    // Filtering with --package packages only the requested member.
    let dist_one = root.join("dist-one");
    std::fs::create_dir_all(&dist_one).unwrap();
    crate::cli!()
        .args([
            "package",
            "--output-directory",
            "dist-one",
            "--package",
            "alpha",
        ])
        .current_dir(&root)
        .assert()
        .success();
    assert!(dist_one.join("alpha-0.1.0.tgz").exists());
    assert!(!dist_one.join("beta-0.1.0.tgz").exists());

    // Unknown --package fails cleanly.
    let unknown = crate::cli!()
        .args(["package", "--package", "does-not-exist"])
        .current_dir(&root)
        .assert()
        .failure();
    let stderr = String::from_utf8_lossy(&unknown.get_output().stderr);
    assert!(
        stderr.contains("not found in workspace"),
        "expected missing package error, got:\n{stderr}"
    );
}
