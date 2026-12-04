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

//! `cargo xtask deps`: every package from outside the workspace must match a line of
//! `xtask/deps-allowlist.txt` (ADR-0004, first-party dependencies only).
//!
//! The check reads `cargo metadata` with every feature and no platform filter, so it sees what
//! any build on any target could use. A package matches a line when the name and source are the
//! same and its version is in the line's range. A package from Git or from a path outside the
//! workspace always fails, because nothing pins what code it holds.

use std::path::Path;

use crate::metadata::Metadata;
use crate::problem::Problem;
use crate::workspace;

/// The allowlist, relative to the workspace root.
pub(crate) const ALLOWLIST: &str = "xtask/deps-allowlist.txt";

/// Runs the check on the workspace at `root`.
pub(crate) fn run(root: &Path) -> Vec<Problem> {
    let text = match workspace::read(root, &root.join(ALLOWLIST)) {
        Ok(text) => text,
        Err(problem) => return vec![problem],
    };
    let entries = match parse_allowlist(&text) {
        Ok(entries) => entries,
        Err(problems) => return problems,
    };
    match Metadata::load(root) {
        Ok(metadata) => check(&metadata, &entries),
        Err(problem) => vec![problem],
    }
}

/// One line of the allowlist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    /// The line it is on, counted from 1.
    line: usize,
    name: String,
    requirement: Requirement,
    source: String,
}

/// A version requirement in Cargo's default (caret) form, such as `0.4`: one to three numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Requirement {
    text: String,
    parts: Vec<u64>,
}

impl Requirement {
    fn parse(text: &str) -> Option<Requirement> {
        let parts = numbers(text)?;
        (1..=3).contains(&parts.len()).then(|| Requirement {
            text: text.to_owned(),
            parts,
        })
    }

    /// Whether `version` is in the range, as Cargo reads a requirement without an operator:
    /// the leftmost nonzero number stays the same, and the version is at least the one given.
    /// A pre-release or build suffix, such as `0.4.0-alpha`, never matches.
    fn matches(&self, version: &str) -> bool {
        let Some(version) = numbers(version) else {
            return false;
        };
        let [major, minor, patch] = version[..] else {
            return false;
        };
        match self.parts[..] {
            [want_major] => major == want_major,
            [0, want_minor] => major == 0 && minor == want_minor,
            [want_major, want_minor] => major == want_major && minor >= want_minor,
            [0, 0, want_patch] => major == 0 && minor == 0 && patch == want_patch,
            [0, want_minor, want_patch] => major == 0 && minor == want_minor && patch >= want_patch,
            [want_major, want_minor, want_patch] => {
                major == want_major && (minor, patch) >= (want_minor, want_patch)
            }
            _ => false,
        }
    }
}

/// Splits `text` into numbers at its dots, or returns `None` if any part isn't a number made
/// only of ASCII digits.
fn numbers(text: &str) -> Option<Vec<u64>> {
    text.split('.')
        .map(|part| {
            if !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) {
                part.parse().ok()
            } else {
                None
            }
        })
        .collect()
}

/// Reads the allowlist: one `<name> <requirement> <source>` line for each package, with blank
/// lines and lines that start with `#` ignored.
///
/// # Errors
///
/// One problem for each line that isn't in that form or names a source that isn't a registry.
pub(crate) fn parse_allowlist(text: &str) -> Result<Vec<Entry>, Vec<Problem>> {
    let mut entries = Vec::new();
    let mut problems = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = trimmed.split_whitespace().collect();
        let [name, requirement, source] = fields[..] else {
            problems.push(Problem::at_line(
                ALLOWLIST,
                line,
                "expected `<name> <version requirement> <source>`",
            ));
            continue;
        };
        let Some(requirement) = Requirement::parse(requirement) else {
            problems.push(Problem::at_line(
                ALLOWLIST,
                line,
                format!("`{requirement}` isn't a version requirement such as `0.4`"),
            ));
            continue;
        };
        if !(source.starts_with("registry+") || source.starts_with("sparse+")) {
            problems.push(Problem::at_line(
                ALLOWLIST,
                line,
                format!("`{source}` isn't a registry; only a registry package can be allowed"),
            ));
            continue;
        }
        entries.push(Entry {
            line,
            name: name.to_owned(),
            requirement,
            source: source.to_owned(),
        });
    }
    if problems.is_empty() {
        Ok(entries)
    } else {
        Err(problems)
    }
}

/// Checks every package outside the workspace in `metadata` against `entries`.
pub(crate) fn check(metadata: &Metadata, entries: &[Entry]) -> Vec<Problem> {
    let mut problems = Vec::new();
    for package in &metadata.packages {
        if metadata.is_member(package) {
            continue;
        }
        let what = format!("package `{}` {}", package.name, package.version);
        let Some(source) = &package.source else {
            problems.push(Problem::new(format!(
                "{what} is a path dependency outside the workspace (`{}`), which is never allowed",
                metadata.display(package.dir())
            )));
            continue;
        };
        if source.starts_with("git+") {
            problems.push(Problem::new(format!(
                "{what} comes from Git (`{source}`), which is never allowed"
            )));
            continue;
        }
        let named: Vec<&Entry> = entries
            .iter()
            .filter(|entry| entry.name == package.name)
            .collect();
        let allowed = named
            .iter()
            .any(|entry| entry.source == *source && entry.requirement.matches(&package.version));
        if allowed {
            continue;
        }
        let lines: Vec<String> = named
            .iter()
            .map(|entry| {
                format!(
                    "line {} allows {} from `{}`",
                    entry.line, entry.requirement.text, entry.source
                )
            })
            .collect();
        let message = if lines.is_empty() {
            format!("{what} from `{source}` isn't in `{ALLOWLIST}`")
        } else {
            format!(
                "{what} from `{source}` doesn't match `{ALLOWLIST}`: {}",
                lines.join("; ")
            )
        };
        problems.push(Problem::new(message));
    }
    problems
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{ALLOWLIST, Requirement, check, parse_allowlist, run};
    use crate::fixture::{self, GOOD_LIB, Member, TempDir};
    use crate::metadata::{Metadata, Package};
    use crate::workspace;

    const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";
    const ALLOWLIST_TEXT: &str =
        "# a comment\n\nnadir-core 0.4 registry+https://github.com/rust-lang/crates.io-index\n";

    fn package(name: &str, version: &str, source: Option<&str>) -> Package {
        Package {
            id: format!("{name}@{version}"),
            name: name.to_owned(),
            version: version.to_owned(),
            source: source.map(str::to_owned),
            manifest_path: PathBuf::from(format!("/elsewhere/{name}/Cargo.toml")),
            dependencies: Vec::new(),
            targets: Vec::new(),
        }
    }

    /// A workspace with one member, `hardshell-core`, and `others` from outside it.
    fn metadata(others: Vec<Package>) -> Metadata {
        let mut packages = vec![package("hardshell-core", "0.1.0", None)];
        packages.extend(others);
        Metadata {
            root: PathBuf::from("/repo"),
            members: vec!["hardshell-core@0.1.0".to_owned()],
            packages,
        }
    }

    fn problems(others: Vec<Package>) -> Vec<String> {
        let entries = parse_allowlist(ALLOWLIST_TEXT).unwrap();
        check(&metadata(others), &entries)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn passes_members_and_allowed_packages() {
        assert_eq!(
            problems(vec![package("nadir-core", "0.4.0", Some(CRATES_IO))]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn rejects_a_package_the_allowlist_does_not_name() {
        assert_eq!(
            problems(vec![package("serde", "1.0.200", Some(CRATES_IO))]),
            [format!(
                "package `serde` 1.0.200 from `{CRATES_IO}` isn't in `xtask/deps-allowlist.txt`"
            )]
        );
    }

    #[test]
    fn rejects_a_version_outside_the_range() {
        assert_eq!(
            problems(vec![package("nadir-core", "0.5.0", Some(CRATES_IO))]),
            [format!(
                "package `nadir-core` 0.5.0 from `{CRATES_IO}` doesn't match \
                 `xtask/deps-allowlist.txt`: line 3 allows 0.4 from `{CRATES_IO}`"
            )]
        );
    }

    #[test]
    fn rejects_the_same_name_from_another_registry() {
        let other = "sparse+https://registry.example.com/index/";
        assert_eq!(
            problems(vec![package("nadir-core", "0.4.0", Some(other))]),
            [format!(
                "package `nadir-core` 0.4.0 from `{other}` doesn't match \
                 `xtask/deps-allowlist.txt`: line 3 allows 0.4 from `{CRATES_IO}`"
            )]
        );
    }

    #[test]
    fn rejects_git_packages_even_when_listed() {
        let git = "git+https://github.com/jabbott-iii/Nadir?rev=af17ec2#af17ec2";
        assert_eq!(
            problems(vec![package("nadir-core", "0.4.0", Some(git))]),
            [format!(
                "package `nadir-core` 0.4.0 comes from Git (`{git}`), which is never allowed"
            )]
        );
    }

    #[test]
    fn rejects_path_packages_outside_the_workspace() {
        assert_eq!(
            problems(vec![package("nadir-core", "0.4.0", None)]),
            [
                "package `nadir-core` 0.4.0 is a path dependency outside the workspace \
              (`../elsewhere/nadir-core`), which is never allowed"
            ]
        );
    }

    #[test]
    fn reports_every_package_that_fails() {
        assert_eq!(
            problems(vec![
                package("a", "1.0.0", Some(CRATES_IO)),
                package("nadir-core", "0.4.9", Some(CRATES_IO)),
                package("b", "2.0.0", Some(CRATES_IO)),
            ])
            .len(),
            2
        );
    }

    fn matches(requirement: &str, version: &str) -> bool {
        Requirement::parse(requirement).unwrap().matches(version)
    }

    #[test]
    fn requirements_follow_cargo_caret_ranges() {
        let cases = [
            ("0.4", "0.4.0", true),
            ("0.4", "0.4.17", true),
            ("0.4", "0.3.9", false),
            ("0.4", "0.5.0", false),
            ("0.4", "1.4.0", false),
            ("0.4.2", "0.4.2", true),
            ("0.4.2", "0.4.9", true),
            ("0.4.2", "0.4.1", false),
            ("0.4.2", "0.5.0", false),
            ("0.0.3", "0.0.3", true),
            ("0.0.3", "0.0.4", false),
            ("0", "0.9.9", true),
            ("0", "1.0.0", false),
            ("1", "1.9.0", true),
            ("1", "2.0.0", false),
            ("1.2", "1.2.0", true),
            ("1.2", "1.9.0", true),
            ("1.2", "1.1.9", false),
            ("1.2", "2.0.0", false),
            ("1.2.3", "1.2.3", true),
            ("1.2.3", "1.3.0", true),
            ("1.2.3", "1.2.2", false),
            ("1.2.3", "2.0.0", false),
        ];
        for (requirement, version, expected) in cases {
            assert_eq!(
                matches(requirement, version),
                expected,
                "{requirement} against {version}"
            );
        }
    }

    #[test]
    fn requirements_reject_pre_releases_and_malformed_versions() {
        for version in ["0.4.0-alpha", "0.4.0+build", "0.4", "0.4.0.1", "", "0.4.x"] {
            assert!(!matches("0.4", version), "{version}");
        }
    }

    #[test]
    fn requirements_must_be_one_to_three_numbers() {
        for text in ["", "^0.4", "0.4.*", "1.2.3.4", "0..4", "a"] {
            assert_eq!(Requirement::parse(text), None, "{text}");
        }
    }

    #[test]
    fn allowlist_rejects_malformed_lines() {
        let text = "nadir-core 0.4\nnadir-core ^0.4 registry+x\n\
                    nadir-core 0.4 git+https://example.com/nadir\nok 1 sparse+https://x/\n";
        let problems: Vec<String> = parse_allowlist(text)
            .unwrap_err()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            problems,
            [
                "xtask/deps-allowlist.txt:1: expected `<name> <version requirement> <source>`",
                "xtask/deps-allowlist.txt:2: `^0.4` isn't a version requirement such as `0.4`",
                "xtask/deps-allowlist.txt:3: `git+https://example.com/nadir` isn't a registry; \
                 only a registry package can be allowed",
            ]
        );
    }

    #[test]
    fn the_real_allowlist_allows_only_nadir_core() {
        let text = std::fs::read_to_string(workspace::root().join(ALLOWLIST)).unwrap();
        let entries = parse_allowlist(&text).unwrap();
        let names: Vec<(&str, &str, &str)> = entries
            .iter()
            .map(|entry| {
                (
                    entry.name.as_str(),
                    entry.requirement.text.as_str(),
                    entry.source.as_str(),
                )
            })
            .collect();
        assert_eq!(names, [("nadir-core", "0.4", CRATES_IO)]);
    }

    #[test]
    fn passes_the_real_workspace() {
        let problems: Vec<String> = run(&workspace::root())
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(problems, Vec::<String>::new());
    }

    #[test]
    fn fails_a_fixture_with_a_path_package_outside_it() {
        let dir = TempDir::new("deps-outside");
        dir.write(
            "outside/Cargo.toml",
            "[package]\nname = \"outside\"\nversion = \"0.2.0\"\nedition = \"2024\"\n",
        );
        dir.write("outside/src/lib.rs", "");
        let workspace = fixture::workspace_in(
            &dir,
            "ws",
            &[Member {
                dir: "a",
                name: "a",
                tables: "[dependencies]\noutside = { path = \"../../outside\" }\n",
                root: ("src/lib.rs", GOOD_LIB),
            }],
        );
        dir.write(&format!("ws/{ALLOWLIST}"), ALLOWLIST_TEXT);
        let problems: Vec<String> = run(&workspace).iter().map(ToString::to_string).collect();
        assert_eq!(
            problems,
            [
                "package `outside` 0.2.0 is a path dependency outside the workspace \
              (`../outside`), which is never allowed"
            ]
        );
    }

    #[test]
    fn fails_a_fixture_whose_lock_file_has_crates_io_packages() {
        // A directory source stands in for crates.io, the way `cargo vendor` sets one up, so
        // the lock file names crates.io packages and the test needs no network.
        let dir = TempDir::new("deps-crates-io");
        for (name, version) in [
            ("leftpad", "1.0.0"),
            ("nadir-core", "0.4.9"),
            ("nadir-core", "0.5.0"),
        ] {
            let folder = format!("vendor/{name}-{version}");
            dir.write(
                &format!("{folder}/Cargo.toml"),
                &format!(
                    "[package]\nname = \"{name}\"\nversion = \"{version}\"\nedition = \"2024\"\n"
                ),
            );
            dir.write(&format!("{folder}/src/lib.rs"), "");
            dir.write(
                &format!("{folder}/.cargo-checksum.json"),
                "{\"files\":{},\"package\":null}",
            );
        }
        dir.write(
            "ws/.cargo/config.toml",
            "[source.crates-io]\nreplace-with = \"vendored\"\n\n\
             [source.vendored]\ndirectory = \"../vendor\"\n",
        );
        let workspace = fixture::workspace_in(
            &dir,
            "ws",
            &[
                Member {
                    dir: "a",
                    name: "a",
                    tables: "[dependencies]\nleftpad = \"1\"\nnadir-core = \"0.4\"\n",
                    root: ("src/lib.rs", GOOD_LIB),
                },
                Member {
                    dir: "b",
                    name: "b",
                    tables: "[dependencies]\nnadir-core = \"0.5\"\n",
                    root: ("src/lib.rs", GOOD_LIB),
                },
            ],
        );
        dir.write(&format!("ws/{ALLOWLIST}"), ALLOWLIST_TEXT);
        let problems: Vec<String> = run(&workspace).iter().map(ToString::to_string).collect();
        assert_eq!(
            problems,
            [
                format!(
                    "package `leftpad` 1.0.0 from `{CRATES_IO}` isn't in `xtask/deps-allowlist.txt`"
                ),
                format!(
                    "package `nadir-core` 0.5.0 from `{CRATES_IO}` doesn't match \
                     `xtask/deps-allowlist.txt`: line 3 allows 0.4 from `{CRATES_IO}`"
                ),
            ]
        );
    }

    #[test]
    fn fails_without_an_allowlist() {
        let dir = fixture::workspace(
            "deps-no-allowlist",
            &[Member {
                dir: "a",
                name: "a",
                tables: "",
                root: ("src/lib.rs", GOOD_LIB),
            }],
        );
        // The OS's own message differs between Linux, macOS, and Windows.
        let os_message = std::fs::read_to_string(dir.path().join(ALLOWLIST))
            .unwrap_err()
            .to_string();
        let problems: Vec<String> = run(dir.path()).iter().map(ToString::to_string).collect();
        assert_eq!(
            problems,
            [format!(
                "xtask/deps-allowlist.txt: can't read the file: {os_message}"
            )]
        );
    }
}
