use std::path::Path;

use buffrs::lock::DigestAlgorithm;
use pretty_assertions::{assert_eq, assert_ne};

mod package;
mod workspace;

const ORIGINAL: &str =
    "syntax = \"proto3\";\n\npackage remote;\n\nmessage Data {\n  string value = 1;\n}\n";
const REPLACEMENT: &str =
    "syntax = \"proto3\";\n\npackage remote;\n\nmessage Data {\n  string replaced = 1;\n}\n";

/// What an install left behind after the locked artifact was replaced in the registry.
#[derive(Debug, PartialEq)]
struct Outcome {
    install_succeeded: bool,
    locked_digest: String,
    replacement_in_cache: bool,
    replacement_in_vendor: bool,
}

/// Locks a dependency, replaces its artifact in the registry, then installs again with the same
/// `Proto.lock` and an empty cache. That install must fail and leave no trace, until the locked
/// entry is removed to accept the replacement.
///
/// `root` holds `Proto.lock`, `dependant` is the package that depends on the replaced artifact.
fn assert_replaced_artifact_is_rejected(registry: &str, root: &Path, dependant: &Path) {
    let buffrs_home = root.join("$HOME");
    let lockfile = root.join("Proto.lock");
    let artifact = format!("{registry}/test-repo/remote-lib/remote-lib-0.1.0.tgz");

    let install = |cache: &Path| {
        crate::cli!()
            .arg("install")
            .env("BUFFRS_HOME", &buffrs_home)
            .env("BUFFRS_CACHE", cache)
            .current_dir(root)
            .assert()
    };

    // 1. Publish the original and lock it
    crate::publish_test_library(
        root,
        &buffrs_home,
        registry,
        "test-repo",
        "remote-lib",
        None,
        "remote.proto",
        ORIGINAL,
    );

    crate::cli!()
        .args(["add", "--registry", registry, "test-repo/remote-lib@=0.1.0"])
        .env("BUFFRS_HOME", &buffrs_home)
        .current_dir(dependant)
        .assert()
        .success();

    install(&root.join("cache-lock")).success();

    let original_digest = sha256(&crate::get_artifact(&artifact));
    assert_eq!(locked_digest(&lockfile), original_digest);

    // Control: an empty cache alone does not make the install fail
    install(&root.join("cache-control")).success();
    assert_eq!(locked_digest(&lockfile), original_digest);

    // 2. Replace the artifact. `buffrs publish` refuses to do this, so upload it directly
    let lib_dir = root.join("remote-lib");
    std::fs::write(lib_dir.join("proto/remote.proto"), REPLACEMENT).unwrap();

    crate::cli!()
        .arg("package")
        .env("BUFFRS_HOME", &buffrs_home)
        .current_dir(&lib_dir)
        .assert()
        .success();

    let replacement = std::fs::read(lib_dir.join("remote-lib-0.1.0.tgz")).unwrap();
    let replacement_digest = sha256(&replacement);
    crate::put_artifact(&artifact, replacement);

    assert_ne!(replacement_digest, original_digest);
    assert_eq!(sha256(&crate::get_artifact(&artifact)), replacement_digest);

    // 3. Install again with the same lockfile and an empty cache
    let cache = root.join("cache-replaced");
    let result = install(&cache);
    let output = result.get_output();

    // 4. The replacement must be rejected before it reaches the lockfile, cache or vendor directory
    let cached = cache.join(format!(
        "remote-lib.{}.tgz",
        replacement_digest.replace(':', ".")
    ));
    let vendored = dependant.join("proto/vendor/remote-lib/remote.proto");

    assert_eq!(
        Outcome {
            install_succeeded: false,
            locked_digest: original_digest.clone(),
            replacement_in_cache: false,
            replacement_in_vendor: false,
        },
        Outcome {
            install_succeeded: output.status.success(),
            locked_digest: locked_digest(&lockfile),
            replacement_in_cache: cached.exists(),
            replacement_in_vendor: std::fs::read_to_string(&vendored)
                .is_ok_and(|content| content == REPLACEMENT),
        },
        "replacement artifact ({replacement_digest}) was not rejected"
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("digest mismatch"),
        "expected a digest mismatch, got: {stderr}"
    );
    assert!(
        stderr.contains("remove its entry"),
        "expected help on accepting the replacement, got: {stderr}"
    );

    // 5. Follow the help: remove the entry and install again. The original is still in this cache,
    //    which must not bring it back
    let locked = std::fs::read_to_string(&lockfile).unwrap();
    let (without_entry, _) = locked.split_once("[[packages]]").unwrap();
    std::fs::write(&lockfile, without_entry).unwrap();

    install(&root.join("cache-lock")).success();
    assert_eq!(locked_digest(&lockfile), replacement_digest);
    assert_eq!(std::fs::read_to_string(&vendored).unwrap(), REPLACEMENT);
}

fn sha256(bytes: &[u8]) -> String {
    DigestAlgorithm::SHA256.digest(bytes).to_string()
}

/// Reads the digest of the only package in the lockfile
fn locked_digest(lockfile: &Path) -> String {
    let content = std::fs::read_to_string(lockfile).unwrap();
    let digests: Vec<_> = content
        .lines()
        .filter_map(|line| line.strip_prefix("digest = "))
        .collect();

    assert_eq!(digests.len(), 1, "expected one locked package: {content}");
    digests[0].trim_matches('"').to_owned()
}
