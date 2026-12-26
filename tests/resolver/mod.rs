// (c) Copyright 2025 Helsing GmbH. All rights reserved.

use std::collections::HashMap;
use std::path::PathBuf;

use buffrs::{
    credentials::Credentials,
    io::File,
    lock::{LockedPackage, Lockfile, PackageLockfile},
    manifest::{Dependency, LocalDependencyManifest, PackageManifest, PackagesManifest},
    operations::install::NetworkMode,
    package::{Package, PackageName, PackageType},
    registry::RegistryUri,
    resolver::{DependencyGraph, DependencyNode, DependencySource},
};
use semver::{Version, VersionReq};
use tempfile::TempDir;

/// Helper to get full error chain as a string for testing
fn error_chain_to_string(error: &miette::Report) -> String {
    let mut chain = vec![error.to_string()];
    let mut source = error.source();
    while let Some(err) = source {
        chain.push(err.to_string());
        source = err.source();
    }
    chain.join("\n")
}

fn create_test_manifest(
    name: &str,
    package_type: PackageType,
    dependencies: Vec<Dependency>,
) -> PackagesManifest {
    PackagesManifest::builder()
        .package(PackageManifest {
            kind: package_type,
            name: name.parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(dependencies)
        .build()
}

#[tokio::test]
async fn test_empty_graph() {
    let manifest = create_test_manifest("test-package", PackageType::Lib, vec![]);
    let temp_dir = TempDir::new().expect("create temp dir");
    let credentials = Credentials::default();

    let graph = DependencyGraph::build(
        &manifest,
        temp_dir.path(),
        &credentials,
        None,
        NetworkMode::Online,
    )
    .await
    .expect("build graph");

    assert_eq!(graph.nodes.len(), 0);
}

#[tokio::test]
async fn test_single_local_dependency() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let credentials = Credentials::default();
    let lib_dir = temp_dir.path().join("lib-package");
    std::fs::create_dir(&lib_dir).expect("create lib dir");
    std::fs::create_dir_all(lib_dir.join("proto")).expect("create proto dir");

    // Create a lib package with no dependencies
    let lib_manifest = create_test_manifest("lib-package", PackageType::Lib, vec![]);
    lib_manifest
        .save_to(&lib_dir)
        .await
        .expect("write lib manifest");

    // Create an API package that depends on the lib
    let api_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Api,
            name: "api-package".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![Dependency {
            package: "lib-package".parse().expect("valid package name"),
            manifest: LocalDependencyManifest {
                path: lib_dir.clone(),
            }
            .into(),
        }])
        .build();

    let graph = DependencyGraph::build(
        &api_manifest,
        temp_dir.path(),
        &credentials,
        None,
        NetworkMode::Online,
    )
    .await
    .expect("build graph");

    assert_eq!(graph.nodes.len(), 1);
    let lib_node = graph
        .nodes
        .get(&"lib-package".parse().expect("valid package name"))
        .expect("lib node exists");
    assert_eq!(lib_node.dependencies.len(), 0);
    assert!(matches!(lib_node.package_type, Some(PackageType::Lib)));
}

#[tokio::test]
async fn test_transitive_dependencies() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let credentials = Credentials::default();

    // Create lib2 (no dependencies)
    let lib2_dir = temp_dir.path().join("lib2");
    std::fs::create_dir(&lib2_dir).expect("create lib2 dir");
    std::fs::create_dir_all(lib2_dir.join("proto")).expect("create proto dir");
    let lib2_manifest = create_test_manifest("lib2", PackageType::Lib, vec![]);
    lib2_manifest
        .save_to(&lib2_dir)
        .await
        .expect("write lib2 manifest");

    // Create lib1 (depends on lib2)
    let lib1_dir = temp_dir.path().join("lib1");
    std::fs::create_dir(&lib1_dir).expect("create lib1 dir");
    std::fs::create_dir_all(lib1_dir.join("proto")).expect("create proto dir");
    let lib1_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Lib,
            name: "lib1".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![Dependency {
            package: "lib2".parse().expect("valid package name"),
            manifest: LocalDependencyManifest {
                path: PathBuf::from("../lib2"),
            }
            .into(),
        }])
        .build();
    lib1_manifest
        .save_to(&lib1_dir)
        .await
        .expect("write lib1 manifest");

    // Create api (depends on lib1)
    let api_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Api,
            name: "api".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![Dependency {
            package: "lib1".parse().expect("valid package name"),
            manifest: LocalDependencyManifest {
                path: lib1_dir.clone(),
            }
            .into(),
        }])
        .build();

    let graph = DependencyGraph::build(
        &api_manifest,
        temp_dir.path(),
        &credentials,
        None,
        NetworkMode::Online,
    )
    .await
    .expect("build graph");

    // Should have both lib1 and lib2 in the graph
    assert_eq!(graph.nodes.len(), 2);

    let lib1_node = graph
        .nodes
        .get(&"lib1".parse().expect("valid package name"))
        .expect("lib1 node exists");
    assert_eq!(lib1_node.dependencies.len(), 1);
    assert!(
        lib1_node
            .dependencies
            .contains(&"lib2".parse().expect("valid package name"))
    );

    let lib2_node = graph
        .nodes
        .get(&"lib2".parse().expect("valid package name"))
        .expect("lib2 node exists");
    assert_eq!(lib2_node.dependencies.len(), 0);
}

#[tokio::test]
async fn test_lib_cannot_depend_on_api() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let credentials = Credentials::default();
    let api_dir = temp_dir.path().join("api-package");
    std::fs::create_dir(&api_dir).expect("create dir");
    std::fs::create_dir_all(api_dir.join("proto")).expect("create proto dir");

    // Create an API package
    let api_manifest = create_test_manifest("api-package", PackageType::Api, vec![]);
    api_manifest
        .save_to(&api_dir)
        .await
        .expect("write manifest");

    // Create a lib package that tries to depend on the API
    let lib_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Lib,
            name: "lib-package".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![Dependency {
            package: "api-package".parse().expect("valid package name"),
            manifest: LocalDependencyManifest {
                path: api_dir.clone(),
            }
            .into(),
        }])
        .build();

    let result = DependencyGraph::build(
        &lib_manifest,
        temp_dir.path(),
        &credentials,
        None,
        NetworkMode::Online,
    )
    .await;

    assert!(result.is_err());
    let err = result.unwrap_err();
    let err_msg = error_chain_to_string(&err);
    assert!(
        err_msg.contains("lib cannot depend") || err_msg.contains("InvalidPackageTypeDependency"),
        "Error message should mention lib/api restriction, got: {}",
        err_msg
    );
}

#[tokio::test]
async fn test_api_can_depend_on_lib() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let credentials = Credentials::default();
    let lib_dir = temp_dir.path().join("lib-package");
    std::fs::create_dir(&lib_dir).expect("create dir");
    std::fs::create_dir_all(lib_dir.join("proto")).expect("create proto dir");

    let lib_manifest = create_test_manifest("lib-package", PackageType::Lib, vec![]);
    lib_manifest
        .save_to(&lib_dir)
        .await
        .expect("write manifest");

    let api_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Api,
            name: "api-package".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![Dependency {
            package: "lib-package".parse().expect("valid package name"),
            manifest: LocalDependencyManifest {
                path: lib_dir.clone(),
            }
            .into(),
        }])
        .build();

    let result = DependencyGraph::build(
        &api_manifest,
        temp_dir.path(),
        &credentials,
        None,
        NetworkMode::Online,
    )
    .await;
    assert!(result.is_ok(), "API should be able to depend on lib");
}

#[tokio::test]
async fn test_circular_dependency_direct() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let credentials = Credentials::default();

    // Create pkg1 directory
    let pkg1_dir = temp_dir.path().join("pkg1");
    std::fs::create_dir(&pkg1_dir).expect("create dir");
    std::fs::create_dir_all(pkg1_dir.join("proto")).expect("create proto dir");

    // Create pkg2 directory
    let pkg2_dir = temp_dir.path().join("pkg2");
    std::fs::create_dir(&pkg2_dir).expect("create dir");
    std::fs::create_dir_all(pkg2_dir.join("proto")).expect("create proto dir");

    // Create pkg2 manifest (depends on pkg1 using absolute path to temp_dir/pkg1)
    let pkg2_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Lib,
            name: "pkg2".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![Dependency {
            package: "pkg1".parse().expect("valid package name"),
            manifest: LocalDependencyManifest {
                path: pkg1_dir.clone(),
            }
            .into(),
        }])
        .build();
    pkg2_manifest
        .save_to(&pkg2_dir)
        .await
        .expect("write manifest");

    // Create pkg1 manifest (depends on pkg2 - circular!)
    let pkg1_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Lib,
            name: "pkg1".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![Dependency {
            package: "pkg2".parse().expect("valid package name"),
            manifest: LocalDependencyManifest {
                path: pkg2_dir.clone(),
            }
            .into(),
        }])
        .build();
    pkg1_manifest
        .save_to(&pkg1_dir)
        .await
        .expect("write manifest");

    // Start building from pkg1's directory
    let result = DependencyGraph::build(
        &pkg1_manifest,
        &pkg1_dir,
        &credentials,
        None,
        NetworkMode::Online,
    )
    .await;

    assert!(result.is_err());
    let err = result.unwrap_err();
    let err_msg = error_chain_to_string(&err);
    assert!(
        err_msg.contains("circular") || err_msg.contains("CircularDependency"),
        "Error should mention circular dependency, got: {}",
        err_msg
    );
}

#[tokio::test]
async fn test_circular_dependency_indirect() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let credentials = Credentials::default();

    // Create pkg3 (no dependencies initially)
    let pkg3_dir = temp_dir.path().join("pkg3");
    std::fs::create_dir(&pkg3_dir).expect("create dir");
    std::fs::create_dir_all(pkg3_dir.join("proto")).expect("create proto dir");

    // Create pkg2 (depends on pkg3)
    let pkg2_dir = temp_dir.path().join("pkg2");
    std::fs::create_dir(&pkg2_dir).expect("create dir");
    std::fs::create_dir_all(pkg2_dir.join("proto")).expect("create proto dir");

    // Create pkg1 (depends on pkg2)
    let pkg1_dir = temp_dir.path().join("pkg1");
    std::fs::create_dir(&pkg1_dir).expect("create dir");
    std::fs::create_dir_all(pkg1_dir.join("proto")).expect("create proto dir");

    // pkg3 depends on pkg1 to create cycle: pkg1 -> pkg2 -> pkg3 -> pkg1
    let pkg3_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Lib,
            name: "pkg3".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![Dependency {
            package: "pkg1".parse().expect("valid package name"),
            manifest: LocalDependencyManifest {
                path: pkg1_dir.clone(),
            }
            .into(),
        }])
        .build();
    pkg3_manifest
        .save_to(&pkg3_dir)
        .await
        .expect("write manifest");

    let pkg2_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Lib,
            name: "pkg2".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![Dependency {
            package: "pkg3".parse().expect("valid package name"),
            manifest: LocalDependencyManifest {
                path: pkg3_dir.clone(),
            }
            .into(),
        }])
        .build();
    pkg2_manifest
        .save_to(&pkg2_dir)
        .await
        .expect("write manifest");

    let pkg1_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Lib,
            name: "pkg1".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![Dependency {
            package: "pkg2".parse().expect("valid package name"),
            manifest: LocalDependencyManifest {
                path: pkg2_dir.clone(),
            }
            .into(),
        }])
        .build();
    pkg1_manifest
        .save_to(&pkg1_dir)
        .await
        .expect("write manifest");

    // Start building from pkg1's directory
    let result = DependencyGraph::build(
        &pkg1_manifest,
        &pkg1_dir,
        &credentials,
        None,
        NetworkMode::Online,
    )
    .await;

    assert!(result.is_err());
    let err = result.unwrap_err();
    let err_msg = error_chain_to_string(&err);
    assert!(
        err_msg.contains("circular") || err_msg.contains("CircularDependency"),
        "Error should mention circular dependency, got: {}",
        err_msg
    );
}

#[tokio::test]
async fn test_diamond_dependency() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let credentials = Credentials::default();

    // Create common (no dependencies)
    let common_dir = temp_dir.path().join("common");
    std::fs::create_dir(&common_dir).expect("create dir");
    std::fs::create_dir_all(common_dir.join("proto")).expect("create proto dir");
    let common_manifest = create_test_manifest("common", PackageType::Lib, vec![]);
    common_manifest
        .save_to(&common_dir)
        .await
        .expect("write manifest");

    // Create lib1 (depends on common)
    let lib1_dir = temp_dir.path().join("lib1");
    std::fs::create_dir(&lib1_dir).expect("create dir");
    std::fs::create_dir_all(lib1_dir.join("proto")).expect("create proto dir");
    let lib1_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Lib,
            name: "lib1".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![Dependency {
            package: "common".parse().expect("valid package name"),
            manifest: LocalDependencyManifest {
                path: PathBuf::from("../common"),
            }
            .into(),
        }])
        .build();
    lib1_manifest
        .save_to(&lib1_dir)
        .await
        .expect("write manifest");

    // Create lib2 (depends on common)
    let lib2_dir = temp_dir.path().join("lib2");
    std::fs::create_dir(&lib2_dir).expect("create dir");
    std::fs::create_dir_all(lib2_dir.join("proto")).expect("create proto dir");
    let lib2_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Lib,
            name: "lib2".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![Dependency {
            package: "common".parse().expect("valid package name"),
            manifest: LocalDependencyManifest {
                path: PathBuf::from("../common"),
            }
            .into(),
        }])
        .build();
    lib2_manifest
        .save_to(&lib2_dir)
        .await
        .expect("write manifest");

    // Create api (depends on both lib1 and lib2, creating diamond)
    let api_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Api,
            name: "api".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![
            Dependency {
                package: "lib1".parse().expect("valid package name"),
                manifest: LocalDependencyManifest {
                    path: lib1_dir.clone(),
                }
                .into(),
            },
            Dependency {
                package: "lib2".parse().expect("valid package name"),
                manifest: LocalDependencyManifest {
                    path: lib2_dir.clone(),
                }
                .into(),
            },
        ])
        .build();

    let graph = DependencyGraph::build(
        &api_manifest,
        temp_dir.path(),
        &credentials,
        None,
        NetworkMode::Online,
    )
    .await
    .expect("build graph");

    // Should have 3 packages (common should appear only once despite being depended on twice)
    assert_eq!(graph.nodes.len(), 3);
    assert!(
        graph
            .nodes
            .contains_key(&"common".parse().expect("valid package name"))
    );
    assert!(
        graph
            .nodes
            .contains_key(&"lib1".parse().expect("valid package name"))
    );
    assert!(
        graph
            .nodes
            .contains_key(&"lib2".parse().expect("valid package name"))
    );
}

#[tokio::test]
async fn test_multiple_dependencies_from_single_package() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let credentials = Credentials::default();

    // Create lib1
    let lib1_dir = temp_dir.path().join("lib1");
    std::fs::create_dir(&lib1_dir).expect("create dir");
    std::fs::create_dir_all(lib1_dir.join("proto")).expect("create proto dir");
    let lib1_manifest = create_test_manifest("lib1", PackageType::Lib, vec![]);
    lib1_manifest
        .save_to(&lib1_dir)
        .await
        .expect("write manifest");

    // Create lib2
    let lib2_dir = temp_dir.path().join("lib2");
    std::fs::create_dir(&lib2_dir).expect("create dir");
    std::fs::create_dir_all(lib2_dir.join("proto")).expect("create proto dir");
    let lib2_manifest = create_test_manifest("lib2", PackageType::Lib, vec![]);
    lib2_manifest
        .save_to(&lib2_dir)
        .await
        .expect("write manifest");

    // Create lib3
    let lib3_dir = temp_dir.path().join("lib3");
    std::fs::create_dir(&lib3_dir).expect("create dir");
    std::fs::create_dir_all(lib3_dir.join("proto")).expect("create proto dir");
    let lib3_manifest = create_test_manifest("lib3", PackageType::Lib, vec![]);
    lib3_manifest
        .save_to(&lib3_dir)
        .await
        .expect("write manifest");

    // Create api that depends on all three
    let api_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Api,
            name: "api".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![
            Dependency {
                package: "lib1".parse().expect("valid package name"),
                manifest: LocalDependencyManifest {
                    path: lib1_dir.clone(),
                }
                .into(),
            },
            Dependency {
                package: "lib2".parse().expect("valid package name"),
                manifest: LocalDependencyManifest {
                    path: lib2_dir.clone(),
                }
                .into(),
            },
            Dependency {
                package: "lib3".parse().expect("valid package name"),
                manifest: LocalDependencyManifest {
                    path: lib3_dir.clone(),
                }
                .into(),
            },
        ])
        .build();

    let graph = DependencyGraph::build(
        &api_manifest,
        temp_dir.path(),
        &credentials,
        None,
        NetworkMode::Online,
    )
    .await
    .expect("build graph");

    assert_eq!(graph.nodes.len(), 3);
    assert!(
        graph
            .nodes
            .contains_key(&"lib1".parse().expect("valid package name"))
    );
    assert!(
        graph
            .nodes
            .contains_key(&"lib2".parse().expect("valid package name"))
    );
    assert!(
        graph
            .nodes
            .contains_key(&"lib3".parse().expect("valid package name"))
    );
}

#[tokio::test]
async fn test_local_remote_conflict() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let credentials = Credentials::default();
    let lib_dir = temp_dir.path().join("lib-package");
    std::fs::create_dir(&lib_dir).expect("create dir");
    std::fs::create_dir_all(lib_dir.join("proto")).expect("create proto dir");

    let lib_manifest = create_test_manifest("lib-package", PackageType::Lib, vec![]);
    lib_manifest
        .save_to(&lib_dir)
        .await
        .expect("write manifest");

    // Create a manifest with both local and remote dependency on same package
    // This is a bit contrived but tests the validation logic
    let api_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Api,
            name: "api-package".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![
            Dependency {
                package: "lib-package".parse().expect("valid package name"),
                manifest: LocalDependencyManifest {
                    path: lib_dir.clone(),
                }
                .into(),
            },
            Dependency::new(
                "https://registry.example.com"
                    .parse()
                    .expect("valid package name"),
                "test-repo".to_string(),
                "lib-package".parse().expect("valid package name"),
                VersionReq::parse("=0.1.0").expect("valid version"),
            ),
        ])
        .build();

    let result = DependencyGraph::build(
        &api_manifest,
        temp_dir.path(),
        &credentials,
        None,
        NetworkMode::Online,
    )
    .await;

    // Should detect local/remote conflict
    assert!(result.is_err());
    let err = result.unwrap_err();
    let err_msg = error_chain_to_string(&err);
    assert!(
        err_msg.contains("conflict") || err_msg.contains("LocalRemoteConflict"),
        "Error should mention local/remote conflict, got: {}",
        err_msg
    );
}

#[tokio::test]
async fn test_relative_path_resolution() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let credentials = Credentials::default();

    // Create nested structure: temp_dir/subdir/lib1
    let subdir = temp_dir.path().join("subdir");
    std::fs::create_dir(&subdir).expect("create dir");

    let lib1_dir = subdir.join("lib1");
    std::fs::create_dir(&lib1_dir).expect("create dir");
    std::fs::create_dir_all(lib1_dir.join("proto")).expect("create proto dir");
    let lib1_manifest = create_test_manifest("lib1", PackageType::Lib, vec![]);
    lib1_manifest
        .save_to(&lib1_dir)
        .await
        .expect("write manifest");

    // Create api at temp_dir/api that uses relative path to lib1
    let api_dir = temp_dir.path().join("api");
    std::fs::create_dir(&api_dir).expect("create dir");
    std::fs::create_dir_all(api_dir.join("proto")).expect("create proto dir");

    let api_manifest = PackagesManifest::builder()
        .package(PackageManifest {
            kind: PackageType::Api,
            name: "api".parse().expect("valid package name"),
            version: Version::new(0, 1, 0),
            description: None,
        })
        .dependencies(vec![Dependency {
            package: "lib1".parse().expect("valid package name"),
            manifest: LocalDependencyManifest {
                path: PathBuf::from("subdir/lib1"),
            }
            .into(),
        }])
        .build();

    let graph = DependencyGraph::build(
        &api_manifest,
        temp_dir.path(),
        &credentials,
        None,
        NetworkMode::Online,
    )
    .await
    .expect("build graph");

    assert_eq!(graph.nodes.len(), 1);
    let lib1_node = graph
        .nodes
        .get(&"lib1".parse().expect("valid package name"))
        .expect("node exists");

    if let DependencySource::Local { path } = &lib1_node.source {
        assert!(path.ends_with("subdir/lib1"));
    } else {
        panic!("Expected local dependency source");
    }
}

// Topological Sort Tests
// These tests verify correct ordering without re-testing graph construction

/// Helper function to manually construct a DependencyGraph for testing topological sort
fn build_test_graph(nodes: Vec<(PackageName, Vec<PackageName>)>) -> DependencyGraph {
    let mut graph_nodes = HashMap::new();

    for (name, dependencies) in nodes {
        graph_nodes.insert(
            name.clone(),
            DependencyNode {
                name: name.clone(),
                package_type: Some(PackageType::Lib),
                source: DependencySource::Local {
                    path: PathBuf::from("/tmp"),
                },
                dependencies,
                version: VersionReq::STAR,
                resolved_version: None,
            },
        );
    }

    DependencyGraph {
        nodes: graph_nodes,
        network_mode: NetworkMode::Online,
    }
}

#[test]
fn test_topo_sort_linear_chain() {
    // Graph: a -> b -> c
    // Expected order: c, b, a (dependencies before dependents)
    let graph = build_test_graph(vec![
        ("c".parse().expect("valid package name"), vec![]),
        (
            "b".parse().expect("valid package name"),
            vec!["c".parse().expect("valid package name")],
        ),
        (
            "a".parse().expect("valid package name"),
            vec!["b".parse().expect("valid package name")],
        ),
    ]);

    let sorted = graph.topological_sort().expect("sort should succeed");

    assert_eq!(sorted.len(), 3);

    // Find positions
    let pos_a = sorted
        .iter()
        .position(|n| n.to_string() == "a")
        .expect("a in sorted");
    let pos_b = sorted
        .iter()
        .position(|n| n.to_string() == "b")
        .expect("b in sorted");
    let pos_c = sorted
        .iter()
        .position(|n| n.to_string() == "c")
        .expect("c in sorted");

    // c must come before b, b must come before a
    assert!(pos_c < pos_b, "c should come before b");
    assert!(pos_b < pos_a, "b should come before a");
}

#[test]
fn test_topo_sort_diamond() {
    // Graph: d <- b <- a
    //        d <- c <-/
    // Expected: d before both b and c, b and c before a
    let graph = build_test_graph(vec![
        ("d".parse().expect("valid package name"), vec![]),
        (
            "b".parse().expect("valid package name"),
            vec!["d".parse().expect("valid package name")],
        ),
        (
            "c".parse().expect("valid package name"),
            vec!["d".parse().expect("valid package name")],
        ),
        (
            "a".parse().expect("valid package name"),
            vec![
                "b".parse().expect("valid package name"),
                "c".parse().expect("valid package name"),
            ],
        ),
    ]);

    let sorted = graph.topological_sort().expect("sort should succeed");

    assert_eq!(sorted.len(), 4);

    let pos_a = sorted
        .iter()
        .position(|n| n.to_string() == "a")
        .expect("a in sorted");
    let pos_b = sorted
        .iter()
        .position(|n| n.to_string() == "b")
        .expect("b in sorted");
    let pos_c = sorted
        .iter()
        .position(|n| n.to_string() == "c")
        .expect("c in sorted");
    let pos_d = sorted
        .iter()
        .position(|n| n.to_string() == "d")
        .expect("d in sorted");

    // d must come before b and c
    assert!(pos_d < pos_b, "d should come before b");
    assert!(pos_d < pos_c, "d should come before c");

    // b and c must come before a
    assert!(pos_b < pos_a, "b should come before a");
    assert!(pos_c < pos_a, "c should come before a");
}

#[test]
fn test_topo_sort_multiple_roots() {
    // Graph: a -> c
    //        b -> c
    // Expected: c before both a and b
    let graph = build_test_graph(vec![
        ("c".parse().expect("valid package name"), vec![]),
        (
            "a".parse().expect("valid package name"),
            vec!["c".parse().expect("valid package name")],
        ),
        (
            "b".parse().expect("valid package name"),
            vec!["c".parse().expect("valid package name")],
        ),
    ]);

    let sorted = graph.topological_sort().expect("sort should succeed");

    assert_eq!(sorted.len(), 3);

    let pos_a = sorted
        .iter()
        .position(|n| n.to_string() == "a")
        .expect("a in sorted");
    let pos_b = sorted
        .iter()
        .position(|n| n.to_string() == "b")
        .expect("b in sorted");
    let pos_c = sorted
        .iter()
        .position(|n| n.to_string() == "c")
        .expect("c in sorted");

    // c must come before both a and b
    assert!(pos_c < pos_a, "c should come before a");
    assert!(pos_c < pos_b, "c should come before b");
}

#[test]
fn test_topo_sort_complex_graph() {
    // More complex graph:
    //   e <- d <- a
    //   e <- c <-/
    //   b <- c
    // Expected: e before d and c, d and c before a, c before b
    let graph = build_test_graph(vec![
        ("e".parse().expect("valid package name"), vec![]),
        (
            "d".parse().expect("valid package name"),
            vec!["e".parse().expect("valid package name")],
        ),
        (
            "c".parse().expect("valid package name"),
            vec!["e".parse().expect("valid package name")],
        ),
        (
            "b".parse().expect("valid package name"),
            vec!["c".parse().expect("valid package name")],
        ),
        (
            "a".parse().expect("valid package name"),
            vec![
                "d".parse().expect("valid package name"),
                "c".parse().expect("valid package name"),
            ],
        ),
    ]);

    let sorted = graph.topological_sort().expect("sort should succeed");

    assert_eq!(sorted.len(), 5);

    let pos_a = sorted
        .iter()
        .position(|n| n.to_string() == "a")
        .expect("a in sorted");
    let pos_b = sorted
        .iter()
        .position(|n| n.to_string() == "b")
        .expect("b in sorted");
    let pos_c = sorted
        .iter()
        .position(|n| n.to_string() == "c")
        .expect("c in sorted");
    let pos_d = sorted
        .iter()
        .position(|n| n.to_string() == "d")
        .expect("d in sorted");
    let pos_e = sorted
        .iter()
        .position(|n| n.to_string() == "e")
        .expect("e in sorted");

    // e must come before d and c
    assert!(pos_e < pos_d, "e should come before d");
    assert!(pos_e < pos_c, "e should come before c");

    // d and c must come before a
    assert!(pos_d < pos_a, "d should come before a");
    assert!(pos_c < pos_a, "c should come before a");

    // c must come before b
    assert!(pos_c < pos_b, "c should come before b");
}

#[test]
fn test_topo_sort_single_node() {
    // Graph with just one node
    let graph = build_test_graph(vec![("a".parse().expect("valid package name"), vec![])]);

    let sorted = graph.topological_sort().expect("sort should succeed");

    assert_eq!(sorted.len(), 1);
    assert_eq!(sorted[0].to_string(), "a");
}

#[test]
fn test_topo_sort_parallel_chains() {
    // Two independent chains: a -> b and c -> d
    let graph = build_test_graph(vec![
        ("b".parse().expect("valid package name"), vec![]),
        (
            "a".parse().expect("valid package name"),
            vec!["b".parse().expect("valid package name")],
        ),
        ("d".parse().expect("valid package name"), vec![]),
        (
            "c".parse().expect("valid package name"),
            vec!["d".parse().expect("valid package name")],
        ),
    ]);

    let sorted = graph.topological_sort().expect("sort should succeed");

    assert_eq!(sorted.len(), 4);

    let pos_a = sorted
        .iter()
        .position(|n| n.to_string() == "a")
        .expect("a in sorted");
    let pos_b = sorted
        .iter()
        .position(|n| n.to_string() == "b")
        .expect("b in sorted");
    let pos_c = sorted
        .iter()
        .position(|n| n.to_string() == "c")
        .expect("c in sorted");
    let pos_d = sorted
        .iter()
        .position(|n| n.to_string() == "d")
        .expect("d in sorted");

    // Within each chain, dependencies come first
    assert!(pos_b < pos_a, "b should come before a");
    assert!(pos_d < pos_c, "d should come before c");
}

#[test]
fn test_topo_sort_detects_cycle() {
    // Manually construct a graph with a cycle: a -> b -> a
    // This tests that topological_sort detects cycles as a safety net
    let mut nodes = HashMap::new();

    nodes.insert(
        "a".parse().expect("valid package name"),
        DependencyNode {
            name: "a".parse().expect("valid package name"),
            package_type: Some(PackageType::Lib),
            source: DependencySource::Local {
                path: PathBuf::from("/tmp"),
            },
            dependencies: vec!["b".parse().expect("valid package name")],
            version: VersionReq::STAR,
            resolved_version: None,
        },
    );

    nodes.insert(
        "b".parse().expect("valid package name"),
        DependencyNode {
            name: "b".parse().expect("valid package name"),
            package_type: Some(PackageType::Lib),
            source: DependencySource::Local {
                path: PathBuf::from("/tmp"),
            },
            dependencies: vec!["a".parse().expect("valid package name")],
            version: VersionReq::STAR,
            resolved_version: None,
        },
    );

    let graph = DependencyGraph {
        nodes,
        network_mode: NetworkMode::Online,
    };

    let result = graph.topological_sort();
    assert!(result.is_err(), "should detect cycle");

    let err = result.unwrap_err();
    assert!(
        matches!(
            err,
            buffrs::resolver::DependencyError::CircularDependency(_)
        ),
        "error should be CircularDependency"
    );
}

#[test]
fn test_topo_sort_empty_graph() {
    let graph = DependencyGraph {
        nodes: HashMap::new(),
        network_mode: NetworkMode::Online,
    };

    let sorted = graph.topological_sort().expect("sort should succeed");
    assert_eq!(sorted.len(), 0);
}

/// Offline mode must fail before contacting the registry, including for the
/// version lookup that a range needs when no lockfile entry satisfies it.
#[tokio::test]
async fn test_offline_unlocked_range_does_not_contact_registry() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind listener");
    let addr = listener.local_addr().expect("listener address");

    // Count connections and drop them, so that a request fails instead of hanging.
    let connections = Arc::new(AtomicUsize::new(0));
    let counter = connections.clone();
    tokio::spawn(async move {
        while listener.accept().await.is_ok() {
            counter.fetch_add(1, Ordering::SeqCst);
        }
    });

    let manifest = create_test_manifest(
        "test-package",
        PackageType::Lib,
        vec![Dependency::new(
            format!("http://{addr}/artifactory")
                .parse()
                .expect("valid registry"),
            "test-repo".into(),
            "remote-lib".parse().expect("valid package name"),
            "^1.0.0".parse().expect("valid requirement"),
        )],
    );
    let temp_dir = TempDir::new().expect("create temp dir");

    let error = DependencyGraph::build(
        &manifest,
        temp_dir.path(),
        &Credentials::default(),
        None,
        NetworkMode::Offline,
    )
    .await
    .expect_err("an unlocked dependency cannot be resolved offline");

    assert_eq!(
        connections.load(Ordering::SeqCst),
        0,
        "offline mode must not contact the registry"
    );

    let chain = error_chain_to_string(&error);
    assert!(
        chain.contains("cannot fetch remote-lib in offline mode (required: [^1.0.0])"),
        "expected an offline error, got:\n{chain}"
    );
}

/// The installer checks its own download too, so an install alone does not show that the resolver
/// rejects an artifact that was replaced after it was locked.
#[test]
fn test_download_not_matching_lockfile_is_rejected() {
    crate::with_test_registry(|url| {
        let manifest = create_test_manifest("remote-lib", PackageType::Lib, vec![]);
        let package = Package::create(manifest, Default::default(), false).expect("create package");
        let registry: RegistryUri = url.parse().expect("valid registry");

        crate::put_artifact(
            &format!("{url}/test-repo/remote-lib/remote-lib-0.1.0.tgz"),
            package.tgz.to_vec(),
        );

        let build = |locked: LockedPackage| {
            let dependency = Dependency::new(
                registry.clone(),
                "test-repo".to_owned(),
                "remote-lib".parse().expect("valid package name"),
                VersionReq::parse("=0.1.0").expect("valid version"),
            );
            let manifest = create_test_manifest("root", PackageType::Lib, vec![dependency]);
            let temp_dir = TempDir::new().expect("create temp dir");

            crate::block_on(DependencyGraph::build(
                &manifest,
                temp_dir.path(),
                &Credentials::default(),
                Some(Lockfile::Package(PackageLockfile::from_iter([locked]))),
                NetworkMode::Online,
            ))
        };

        let matching = LockedPackage::lock(&package, registry.clone(), "test-repo".to_owned(), 1);
        let mut replaced = matching.clone();
        replaced.digest = format!("sha256:{}", "0".repeat(64)).parse().unwrap();

        build(matching).expect("matching artifact is accepted");

        let error = error_chain_to_string(&build(replaced).expect_err("expected an error"));
        assert!(error.contains("digest mismatch"), "got: {error}");
    });
}

/// Without a locked package there is no digest to compare, but the registry must still answer with
/// the package that was requested.
#[test]
fn test_unlocked_download_of_another_package_is_rejected() {
    crate::with_test_registry(|url| {
        // Resolves remote-lib@=0.1.0 while the registry serves `artifact` in its place
        let resolve = |artifact: Vec<u8>| {
            crate::put_artifact(
                &format!("{url}/test-repo/remote-lib/remote-lib-0.1.0.tgz"),
                artifact,
            );

            let dependency = Dependency::new(
                url.parse().expect("valid registry"),
                "test-repo".to_owned(),
                "remote-lib".parse().expect("valid package name"),
                VersionReq::parse("=0.1.0").expect("valid version"),
            );
            let manifest = create_test_manifest("root", PackageType::Lib, vec![dependency]);
            let temp_dir = TempDir::new().expect("create temp dir");

            crate::block_on(DependencyGraph::build(
                &manifest,
                temp_dir.path(),
                &Credentials::default(),
                None,
                NetworkMode::Online,
            ))
        };

        let package = |name: &str, version: Version| {
            let mut manifest = create_test_manifest(name, PackageType::Lib, vec![]);
            manifest.package.as_mut().unwrap().version = version;
            let package = Package::create(manifest, Default::default(), false);
            package.expect("create package").tgz.to_vec()
        };

        resolve(package("remote-lib", Version::new(0, 1, 0))).expect("requested package");

        for (artifact, served) in [
            (
                package("other-lib", Version::new(0, 1, 0)),
                "other-lib@0.1.0",
            ),
            (
                package("remote-lib", Version::new(0, 2, 0)),
                "remote-lib@0.2.0",
            ),
        ] {
            let error = resolve(artifact).expect_err("expected an error");
            let error = error_chain_to_string(&error);
            let expected = format!("requested remote-lib@0.1.0 but the registry served {served}");
            assert!(error.contains(&expected), "got: {error}");
        }
    });
}
