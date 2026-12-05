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

//! Fixtures for the tests: temporary folders, and small Cargo workspaces built in them, so each
//! check can run against a workspace that breaks its rule.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::cargo;

/// The Apache-2.0 header for a Rust file, with the year the workspace uses.
pub(crate) const RUST_HEADER: &str = "\
// Copyright 2026 Joseph Anthony Abbott III
//
// Licensed under the Apache License, Version 2.0 (the \"License\");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an \"AS IS\" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
";

/// The Apache-2.0 header for a TOML or YAML file: [`RUST_HEADER`] with each line's `//`
/// marker changed to `#`.
pub(crate) fn hash_header() -> String {
    RUST_HEADER
        .lines()
        .map(|line| format!("{}\n", line.replacen("//", "#", 1)))
        .collect()
}

/// A folder under the system's temporary folder, removed when the value is dropped.
pub(crate) struct TempDir(PathBuf);

impl TempDir {
    /// Creates an empty folder whose name holds `name`, the process ID, and a counter, so tests
    /// that run at the same time never share one.
    pub(crate) fn new(name: &str) -> TempDir {
        // Only uniqueness matters, so no ordering with other memory is needed.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("xtask-test-{}-{number}-{name}", std::process::id()));
        if path.exists() {
            fs::remove_dir_all(&path).unwrap();
        }
        fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    /// The folder's path.
    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    /// Writes `contents` to the file at `relative`, creating the folders it needs.
    pub(crate) fn write(&self, relative: &str, contents: &str) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        // Best-effort cleanup: a folder left behind in the temporary folder doesn't change any
        // test's result, and a panic here would hide the test's own failure.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A member package of a fixture workspace.
pub(crate) struct Member<'a> {
    /// Its folder, relative to the workspace root.
    pub(crate) dir: &'a str,
    /// Its name.
    pub(crate) name: &'a str,
    /// The text after its `[package]` table: dependency tables, `[lints]`, `[features]`.
    pub(crate) tables: &'a str,
    /// Its crate root, relative to its folder, with its text: `src/lib.rs` or `src/main.rs`.
    pub(crate) root: (&'a str, &'a str),
}

/// A library crate root that passes every check.
pub(crate) const GOOD_LIB: &str =
    "#![forbid(unsafe_code)]\n#![doc(test(attr(forbid(unsafe_code))))]\n";

/// A binary crate root that passes every check.
pub(crate) const GOOD_MAIN: &str = "#![forbid(unsafe_code)]\n\nfn main() {}\n";

/// Writes a workspace with `members` and its lock file in a new temporary folder, every file
/// with its license header, and the workspace lints that `unsafe-audit` expects.
pub(crate) fn workspace(name: &str, members: &[Member<'_>]) -> TempDir {
    let dir = TempDir::new(name);
    workspace_in(&dir, ".", members);
    dir
}

/// Writes a workspace as [`workspace`] does, in the folder `sub` of `dir`, and returns its root.
pub(crate) fn workspace_in(dir: &TempDir, sub: &str, members: &[Member<'_>]) -> PathBuf {
    let header = hash_header();
    let list: Vec<String> = members
        .iter()
        .map(|member| format!("\"{}\"", member.dir))
        .collect();
    dir.write(
        &format!("{sub}/Cargo.toml"),
        &format!(
            "{header}\n[workspace]\nresolver = \"3\"\nmembers = [{}]\n\n\
             [workspace.lints.rust]\nunsafe_code = \"forbid\"\n",
            list.join(", ")
        ),
    );
    for member in members {
        dir.write(
            &format!("{sub}/{}/Cargo.toml", member.dir),
            &format!(
                "{header}\n[package]\nname = \"{}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n{}",
                member.name, member.tables
            ),
        );
        let (file, text) = member.root;
        dir.write(
            &format!("{sub}/{}/{file}", member.dir),
            &format!("{RUST_HEADER}\n{text}"),
        );
    }
    let root = dir.path().join(sub);
    lock(&root);
    root
}

/// Writes `Cargo.lock` for the workspace at `root`, which `--locked` commands need. The
/// fixtures use only path dependencies, so this needs no network.
pub(crate) fn lock(root: &Path) {
    let output = cargo::command(root, &["generate-lockfile", "--offline"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "cargo generate-lockfile failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Writes a workspace where each of the project's own checks finds one problem that no other
/// check reports, so a test can tell which check ran. [`FAILING_CHECKS`] lists each check with
/// its problem.
pub(crate) fn failing_checks() -> TempDir {
    let lints = "[lints]\nworkspace = true\n";
    let dir = workspace(
        "failing-checks",
        &[
            Member {
                dir: "lite",
                name: "hardshellite",
                tables: lints,
                root: ("src/lib.rs", GOOD_LIB),
            },
            Member {
                dir: "shell",
                name: "hardshell",
                tables: lints,
                root: ("src/main.rs", GOOD_MAIN),
            },
            Member {
                dir: "server",
                name: "hardshelldb",
                tables: lints,
                root: ("src/main.rs", GOOD_MAIN),
            },
        ],
    );
    dir.write("xtask/deps-allowlist.txt", "nothing-here\n");
    dir.write("docs/01-architecture.md", "# Architecture\n");
    dir.write(
        "lite/src/odd.rs",
        "fn f() -> bool {\n    unsafe { cfg!(test) }\n}\n",
    );
    dir
}

/// Each of the project's own checks, by its command, with the one problem it finds in the
/// workspace that [`failing_checks`] writes.
pub(crate) const FAILING_CHECKS: [(&str, &str); 5] = [
    (
        "deps",
        "xtask/deps-allowlist.txt:1: expected `<name> <version requirement> <source>`",
    ),
    (
        "layers",
        "docs/01-architecture.md: no `### Dependency matrix` heading",
    ),
    (
        "unsafe-audit",
        "lite/src/odd.rs:2: `unsafe` outside a comment or a literal",
    ),
    (
        "headers",
        "lite/src/odd.rs:1: the license header (ADR-0020) needs \
         `// Copyright <year> Joseph Anthony Abbott III` here, but found `fn f() -> bool {`",
    ),
    (
        "release-no-testing",
        "lite/src/odd.rs:2: `cfg!` names `test`, which makes code behave differently under test",
    ),
];
