// Copyright 2026 Joseph Anthony Abbott III
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! The files the checks read: finding the workspace root, listing its files, reading them, and
//! naming them in problem lines.

use std::fs::{self, DirEntry, FileType};
use std::io;
use std::path::{Component, Path, PathBuf};

use crate::problem::Problem;

/// Returns the workspace root, the parent of the `xtask` package's folder.
pub(crate) fn root() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .map_or_else(|| manifest_dir.to_path_buf(), Path::to_path_buf)
}

/// Names `path` the way problem lines do: relative to `root`, with `..` for each folder it
/// climbs out of, and its parts joined by `/` on every OS. A path that shares no ancestor with
/// `root`, such as one on another Windows drive, keeps its full form.
pub(crate) fn display(root: &Path, path: &Path) -> String {
    let root_parts: Vec<Component<'_>> = root.components().collect();
    let path_parts: Vec<Component<'_>> = path.components().collect();
    let common = root_parts
        .iter()
        .zip(&path_parts)
        .take_while(|(a, b)| a == b)
        .count();
    if common == 0 {
        return path.to_string_lossy().replace('\\', "/");
    }
    let climbs = root_parts.len() - common;
    let mut parts = vec!["..".to_owned(); climbs];
    parts.extend(
        path_parts
            .iter()
            .skip(common)
            .map(|component| component.as_os_str().to_string_lossy().into_owned()),
    );
    parts.join("/")
}

/// Reads a file as UTF-8 text.
///
/// # Errors
///
/// A problem naming the file when it can't be read or isn't UTF-8.
pub(crate) fn read(root: &Path, path: &Path) -> Result<String, Problem> {
    fs::read_to_string(path).map_err(|error| {
        Problem::in_file(
            &display(root, path),
            format!("can't read the file: {error}"),
        )
    })
}

/// Lists every file under `root` whose name `wanted` accepts, sorted by path.
///
/// The walk skips Cargo's build folder (`target/` at the root) and every folder whose name
/// starts with `.`, such as `.git/`; a check that reads files there, such as the workflows in
/// `.github/workflows/`, lists them itself. A symbolic link is a problem, because following it
/// could leave the workspace or loop, and skipping it could hide a file from the checks.
///
/// # Errors
///
/// One problem for each folder that can't be listed, each entry whose type can't be read, and
/// each symbolic link.
pub(crate) fn files(
    root: &Path,
    wanted: impl Fn(&str) -> bool,
) -> Result<Vec<PathBuf>, Vec<Problem>> {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) => {
                problems.push(Problem::in_file(
                    &display(root, &folder),
                    format!("can't list the folder: {error}"),
                ));
                continue;
            }
        };
        for entry in entries {
            let (path, name, kind) = match read_entry(root, &folder, entry) {
                Ok(read) => read,
                Err(problem) => {
                    problems.push(problem);
                    continue;
                }
            };
            if kind.is_symlink() {
                problems.push(Problem::in_file(
                    &display(root, &path),
                    "is a symbolic link, which the checks don't follow",
                ));
            } else if kind.is_dir() {
                let build_folder = folder == root && name == "target";
                if !build_folder && !name.starts_with('.') {
                    folders.push(path);
                }
            } else if wanted(&name) {
                found.push(path);
            }
        }
    }
    if problems.is_empty() {
        found.sort();
        Ok(found)
    } else {
        problems.sort_by_key(ToString::to_string);
        Err(problems)
    }
}

/// Reads the path, name, and type of one entry that listing `folder` returned.
///
/// # Errors
///
/// A problem naming `folder` when the listing failed at this entry, or naming the entry when its
/// type can't be read.
fn read_entry(
    root: &Path,
    folder: &Path,
    entry: io::Result<DirEntry>,
) -> Result<(PathBuf, String, FileType), Problem> {
    let entry = entry.map_err(|error| {
        Problem::in_file(
            &display(root, folder),
            format!("can't list the folder: {error}"),
        )
    })?;
    let path = entry.path();
    let name = entry.file_name().to_string_lossy().into_owned();
    let kind = entry.file_type().map_err(|error| {
        Problem::in_file(
            &display(root, &path),
            format!("can't read the file's type: {error}"),
        )
    })?;
    Ok((path, name, kind))
}

/// Whether a file name is a Rust source file's.
pub(crate) fn is_rust(name: &str) -> bool {
    name.ends_with(".rs")
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::Path;

    use super::{display, files, is_rust, read, read_entry, root};
    use crate::fixture::TempDir;

    #[test]
    fn root_holds_the_workspace_manifest() {
        let manifest = std::fs::read_to_string(root().join("Cargo.toml")).unwrap();
        assert!(manifest.contains("[workspace]"));
    }

    #[test]
    fn display_is_relative_with_forward_slashes() {
        let root = Path::new("/work/repo");
        assert_eq!(
            display(
                root,
                &root.join("crates").join("core").join("src").join("lib.rs")
            ),
            "crates/core/src/lib.rs"
        );
        assert_eq!(display(root, root), "");
        assert_eq!(display(root, Path::new("/work/other/a")), "../other/a");
        assert_eq!(
            display(root, Path::new("/elsewhere/file.rs")),
            "../../elsewhere/file.rs"
        );
        assert_eq!(display(Path::new("repo"), Path::new("other")), "other");
    }

    #[test]
    fn files_skips_the_build_folder_and_hidden_folders() {
        let dir = TempDir::new("walk");
        for file in [
            "src/lib.rs",
            "src/nested/deep.rs",
            "notes.txt",
            "target/debug/build.rs",
            ".git/hook.rs",
            "crates/a/target/kept.rs",
        ] {
            dir.write(file, "");
        }
        let found: Vec<String> = files(dir.path(), is_rust)
            .unwrap()
            .iter()
            .map(|path| display(dir.path(), path))
            .collect();
        assert_eq!(
            found,
            [
                "crates/a/target/kept.rs",
                "src/lib.rs",
                "src/nested/deep.rs"
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn files_reports_symbolic_links() {
        let dir = TempDir::new("walk-link");
        dir.write("src/lib.rs", "");
        std::os::unix::fs::symlink(dir.path().join("src"), dir.path().join("link")).unwrap();
        let problems: Vec<String> = files(dir.path(), is_rust)
            .unwrap_err()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            problems,
            ["link: is a symbolic link, which the checks don't follow"]
        );
    }

    #[test]
    fn read_names_a_file_it_cannot_read() {
        let dir = TempDir::new("read");
        let path = dir.path().join("missing.rs");
        // The OS's own message differs between Linux, macOS, and Windows.
        let os_message = std::fs::read_to_string(&path).unwrap_err().to_string();
        assert_eq!(
            read(dir.path(), &path).unwrap_err().to_string(),
            format!("missing.rs: can't read the file: {os_message}")
        );
    }

    // A listing that fails partway can't be set up on purpose, so this test hands `read_entry`
    // the error directly.
    #[test]
    fn read_entry_names_the_folder_when_the_listing_fails() {
        let dir = TempDir::new("entry");
        let entry = Err(io::Error::other("the device went away"));
        assert_eq!(
            read_entry(dir.path(), &dir.path().join("src"), entry)
                .unwrap_err()
                .to_string(),
            "src: can't list the folder: the device went away"
        );
    }
}
