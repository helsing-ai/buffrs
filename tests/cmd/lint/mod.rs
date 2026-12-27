use crate::VirtualFileSystem;

#[test]
fn fixture() {
    let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("in"));

    crate::cli!()
        .arg("lint")
        .current_dir(vfs.root())
        .assert()
        .success()
        .stdout(include_str!("stdout.log"))
        .stderr(include_str!("stderr.log"));
}

#[test]
fn exits_with_failure_when_a_rule_is_violated() {
    let vfs = VirtualFileSystem::empty();
    let root = vfs.root();

    crate::cli!()
        .args(["init", "--lib", "my-protos"])
        .current_dir(&root)
        .assert()
        .success();

    std::fs::write(
        root.join("proto/my_protos.proto"),
        "syntax = \"proto3\";\npackage wrongpkg;\nmessage Foo { string bar = 1; }\n",
    )
    .unwrap();

    let output = crate::cli!()
        .arg("lint")
        .current_dir(&root)
        .assert()
        .failure();

    let stderr = String::from_utf8_lossy(&output.get_output().stderr);
    assert!(
        stderr.contains("wrongpkg"),
        "expected the package-name violation in stderr, got:\n{stderr}"
    );
    assert!(
        stderr.contains("found 1 rule violation(s)"),
        "expected a failing lint summary in stderr, got:\n{stderr}"
    );
}

#[test]
fn allow_warnings_still_fails_on_errors() {
    let vfs = VirtualFileSystem::empty();
    let root = vfs.root();

    crate::cli!()
        .args(["init", "--lib", "my-protos"])
        .current_dir(&root)
        .assert()
        .success();

    std::fs::write(
        root.join("proto/my_protos.proto"),
        "syntax = \"proto3\";\npackage wrongpkg;\nmessage Foo { string bar = 1; }\n",
    )
    .unwrap();

    crate::cli!()
        .args(["lint", "--allow", "warnings"])
        .current_dir(&root)
        .assert()
        .failure();
}

#[test]
fn deny_warnings_keeps_a_clean_package_successful() {
    let vfs = VirtualFileSystem::copy(crate::parent_directory!().join("in"));

    crate::cli!()
        .args(["lint", "--deny", "warnings"])
        .current_dir(vfs.root())
        .assert()
        .success()
        .stdout(include_str!("stdout.log"))
        .stderr(include_str!("stderr.log"));
}

#[test]
fn workspace_lints_all_members_and_supports_package_filter() {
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

    // Clean workspace succeeds.
    crate::cli!()
        .arg("lint")
        .current_dir(&root)
        .assert()
        .success();

    // Introduce a violation in beta only.
    std::fs::write(
        root.join("packages/beta/proto/beta.proto"),
        "syntax = \"proto3\";\npackage wrongpkg;\nmessage Foo { string bar = 1; }\n",
    )
    .unwrap();

    // Whole-workspace lint fails and reports beta's violation.
    let output = crate::cli!()
        .arg("lint")
        .current_dir(&root)
        .assert()
        .failure();
    let stderr = String::from_utf8_lossy(&output.get_output().stderr);
    assert!(
        stderr.contains("wrongpkg"),
        "expected beta violation in stderr, got:\n{stderr}"
    );

    // Filtering to --package alpha skips failing beta and succeeds.
    crate::cli!()
        .args(["lint", "--package", "alpha"])
        .current_dir(&root)
        .assert()
        .success();

    // Filtering to an unknown package fails cleanly.
    let unknown = crate::cli!()
        .args(["lint", "--package", "does-not-exist"])
        .current_dir(&root)
        .assert()
        .failure();
    let unknown_stderr = String::from_utf8_lossy(&unknown.get_output().stderr);
    assert!(
        unknown_stderr.contains("not found in workspace"),
        "expected missing package error, got:\n{unknown_stderr}"
    );
}
