use std::fs;
use std::path::{Path, PathBuf};

use assert_fs::TempDir;
use buffrs::package::Package;
use bytes::Bytes;
use pretty_assertions::{assert_eq, assert_str_eq};

mod cmd;
mod compat;
mod helper;
mod nix;
mod registry;
mod resolver;

pub use helper::*;
pub use registry::*;

/// Create a command which runs the cli
#[macro_export]
macro_rules! cli {
    () => {
        assert_cmd::Command::cargo_bin(assert_cmd::crate_name!())
            .unwrap()
            .env(
                "BUFFRS_HOME",
                &format!("./{}", $crate::VirtualFileSystem::VIRTUAL_HOME),
            )
            .env("BUFFRS_TESTSUITE", "1")
    };
}

/// A virtual file system which enables temporary fs operations
pub struct VirtualFileSystem {
    tmp_dir: TempDir,
    virtual_home: bool,
}

impl VirtualFileSystem {
    const VIRTUAL_HOME: &'static str = "$HOME";
    const ROOT_NAME: &'static str = "root";

    /// Init an empty virtual file system
    pub fn empty() -> Self {
        let tmp_dir = TempDir::new().unwrap();
        let root = tmp_dir.join(Self::ROOT_NAME);

        fs::create_dir(&root).ok();
        fs::create_dir(root.join(Self::VIRTUAL_HOME)).ok();

        Self {
            tmp_dir,
            virtual_home: false,
        }
    }

    /// Init a virtual file system from a local directory
    pub fn copy(template: impl AsRef<Path>) -> Self {
        let tmp_dir = TempDir::new().unwrap();
        let root = tmp_dir.join(Self::ROOT_NAME);

        fs::create_dir(&root).ok();
        utils::copy_dir_contents(template.as_ref(), &root);
        fs::create_dir(root.join(Self::VIRTUAL_HOME)).ok();

        Self {
            tmp_dir,
            virtual_home: false,
        }
    }

    /// Root path to run operations in
    pub fn root(&self) -> PathBuf {
        self.tmp_dir.join(Self::ROOT_NAME)
    }

    /// Enable verification of the virtual home
    pub fn with_virtual_home(mut self) -> Self {
        self.virtual_home = true;
        self
    }

    /// Verify the virtual file system to be equal to a local directory
    pub fn verify_against(&self, expected: impl AsRef<Path>) {
        let files = {
            let filter_vhome = |f: &PathBuf| {
                if self.virtual_home {
                    true
                } else {
                    !f.starts_with(Self::VIRTUAL_HOME)
                }
            };

            let filter_gitkeep = |f: &PathBuf| !f.ends_with(".gitkeep");

            let mut actual_files: Vec<PathBuf> = utils::list_files(self.root())
                .into_iter()
                .map(|f| f.strip_prefix(self.root()).unwrap().to_path_buf())
                .filter(filter_vhome)
                .filter(filter_gitkeep)
                .collect();

            actual_files.sort();

            let mut expected_files: Vec<PathBuf> = utils::list_files(expected.as_ref())
                .into_iter()
                .map(|f| f.strip_prefix(expected.as_ref()).unwrap().to_path_buf())
                .filter(filter_vhome)
                .filter(filter_gitkeep)
                .collect();

            expected_files.sort();

            assert_eq!(
                expected_files, actual_files,
                "found difference in directory structure"
            );

            actual_files
        };

        for file in files {
            let actual = self.root().join(&file);
            let expected = expected.as_ref().join(&file);

            println!("\n-- {} –-\n", file.display());

            if let Some(extension) = file.extension() {
                match FileType::from_extension(extension.to_str().unwrap()) {
                    FileType::Text => {
                        assert_str_eq!(
                            fs::read_to_string(&expected).expect("file cannot be read"),
                            fs::read_to_string(&actual).expect("file cannot be read")
                        );
                    }
                    FileType::Package => {
                        fn read_package(path: &PathBuf) -> Package {
                            Bytes::from(fs::read(path).expect("file cannot be read"))
                                .try_into()
                                .expect("package could not be parsed")
                        }
                        let actual = read_package(&actual);
                        let expected = read_package(&expected);
                        let actual_vfs = VirtualFileSystem::empty();
                        let expected_vfs = VirtualFileSystem::empty();
                        let runtime = tokio::runtime::Builder::new_current_thread()
                            .build()
                            .unwrap();
                        runtime
                            .block_on(actual.unpack(&actual_vfs.root(), false))
                            .expect("package could not be unpacked");
                        runtime
                            .block_on(expected.unpack(&expected_vfs.root(), false))
                            .expect("package could not be unpacked");
                        actual_vfs.verify_against(expected_vfs.root());
                    }
                }
            } else {
                panic!("missing file extension");
            }
        }
    }
}

impl Drop for VirtualFileSystem {
    fn drop(&mut self) {
        fs::remove_dir_all(self.root()).expect("failed to cleanup vfs");
    }
}

#[macro_export]
macro_rules! parent_directory {
    () => {{ std::path::Path::new(file!()).parent().unwrap() }};
}

enum FileType {
    Package,
    Text,
}

impl FileType {
    pub fn from_extension(ext: impl AsRef<str>) -> Self {
        match ext.as_ref() {
            "tgz" => Self::Package,
            "proto" | "toml" | "lock" => Self::Text,
            other => panic!("unrecognized extension type: {other}"),
        }
    }
}

// File System Utilities
pub mod utils {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    use walkdir::WalkDir;

    /// Recursively list all files under `path`, returning their full paths.
    pub fn list_files(path: impl AsRef<Path>) -> Vec<PathBuf> {
        WalkDir::new(path.as_ref())
            .follow_links(true)
            .into_iter()
            .map(|e| e.expect("walkdir error in list_files"))
            .filter(|e| e.file_type().is_file())
            .map(|e| e.into_path())
            .collect()
    }

    /// Copy the contents of `src` into `dst` (without creating a `src`-named subdirectory).
    pub fn copy_dir_contents(src: impl AsRef<Path>, dst: impl AsRef<Path>) {
        let src = src.as_ref();
        let dst = dst.as_ref();
        for entry in WalkDir::new(src).follow_links(true) {
            let entry = entry.unwrap();
            let rel = entry.path().strip_prefix(src).unwrap();
            let target = dst.join(rel);
            if entry.file_type().is_dir() {
                fs::create_dir_all(&target).unwrap();
            } else {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).unwrap();
                }
                fs::copy(entry.path(), &target).unwrap();
            }
        }
    }

    /// Copy `src` as a subdirectory of `dst` (i.e. creates `dst/<src_name>/...`).
    pub fn copy_dir(src: impl AsRef<Path>, dst: impl AsRef<Path>) {
        let src = src.as_ref();
        let target = dst.as_ref().join(src.file_name().unwrap());
        copy_dir_contents(src, &target);
    }

    /// Get the modification time of a file.
    pub fn mtime(path: impl AsRef<Path>) -> SystemTime {
        fs::metadata(path).unwrap().modified().unwrap()
    }

    /// Set the modification time of a (writable) file.
    pub fn set_mtime(path: impl AsRef<Path>, mtime: SystemTime) {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(mtime).unwrap();
    }
}
