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

//! `cargo xtask release-no-testing`: test code never ships.
//!
//! `hardshell-os`'s `testing` feature adds the test fakes `MemVfs` and `FaultVfs`, which tests
//! use as dev dependencies. The check fails if a release build of `hardshellite`, `hardshell`,
//! or `hardshelldb` turns that feature on, as `cargo tree` shows with feature edges and without
//! dev dependencies. It also fails on any `cfg!(…)` that names `test`, because
//! `.claude/rules/testing.md` forbids code that behaves differently under test.

use std::path::Path;

use crate::lexer::{Token, TokenKind};
use crate::problem::Problem;
use crate::unsafe_audit::scan_files;
use crate::{cargo, workspace};

/// The packages that ship: the embedded library, the shell, and the server.
pub(crate) const RELEASED: [&str; 3] = ["hardshellite", "hardshell", "hardshelldb"];

/// The line `cargo tree --edges features --prefix none` prints for the feature.
const TESTING_FEATURE: &str = "hardshell-os feature \"testing\"";

/// The `cargo tree` command for one package: what its build turns on, for every target, with
/// no dev dependencies.
pub(crate) fn tree_args(package: &str) -> [&str; 10] {
    [
        "tree",
        "--locked",
        "--edges",
        "normal,build,features",
        "--target",
        "all",
        "--prefix",
        "none",
        "--package",
        package,
    ]
}

/// Runs the check on the workspace at `root`.
pub(crate) fn run(root: &Path) -> Vec<Problem> {
    let mut problems = Vec::new();
    for package in RELEASED {
        match cargo::output(root, &tree_args(package)) {
            Ok(tree) => problems.extend(testing_in_tree(package, &tree)),
            Err(problem) => problems.push(problem),
        }
    }
    let files = match workspace::files(root, workspace::is_rust) {
        Ok(files) => files,
        Err(found) => {
            problems.extend(found);
            return problems;
        }
    };
    problems.extend(scan_files(root, &files, scan));
    problems
}

/// Reports whether `cargo tree`'s output for `package` turns on the `testing` feature.
pub(crate) fn testing_in_tree(package: &str, tree: &str) -> Option<Problem> {
    tree.lines()
        .any(|line| line.trim_start().starts_with(TESTING_FEATURE))
        .then(|| {
            Problem::new(format!(
                "a release build of `{package}` turns on `hardshell-os`'s `testing` feature, \
                 which adds the test fakes `MemVfs` and `FaultVfs`"
            ))
        })
}

/// Reports every `cfg!` invocation whose input names `test`, such as `cfg!(test)` or
/// `cfg!(not(test))`.
pub(crate) fn scan(display: &str, tokens: &[Token<'_>]) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let [_, bang, open, rest @ ..] = tokens.get(index..).unwrap_or_default() else {
            continue;
        };
        if !(token.is_ident("cfg") && bang.is_punct('!')) {
            continue;
        }
        let Some(close) = closing(open) else {
            continue;
        };
        let opener = open.text;
        let mut depth = 0_usize;
        for inner in rest {
            if inner.kind == TokenKind::Punct && inner.text == opener {
                depth += 1;
            } else if inner.is_punct(close) {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            } else if inner.is_ident("test") {
                problems.push(Problem::at_line(
                    display,
                    token.line,
                    "`cfg!` names `test`, which makes code behave differently under test",
                ));
                break;
            }
        }
    }
    problems
}

/// The character that closes a macro's input opened by `open`, if `open` is a delimiter.
fn closing(open: &Token<'_>) -> Option<char> {
    [('(', ')'), ('[', ']'), ('{', '}')]
        .into_iter()
        .find(|&(opening, _)| open.is_punct(opening))
        .map(|(_, close)| close)
}

#[cfg(test)]
mod tests {
    use super::{RELEASED, run, scan, testing_in_tree, tree_args};
    use crate::fixture::{self, GOOD_LIB, GOOD_MAIN, Member};
    use crate::lexer::tokenize;
    use crate::workspace;

    #[test]
    fn tree_args_name_the_package() {
        assert_eq!(
            tree_args("hardshellite").join(" "),
            "tree --locked --edges normal,build,features --target all --prefix none \
             --package hardshellite"
        );
        assert_eq!(RELEASED, ["hardshellite", "hardshell", "hardshelldb"]);
    }

    #[test]
    fn finds_the_testing_feature_in_a_tree() {
        let tree = "hardshellite v0.1.0 (/repo/crates/hardshellite)\n\
                    hardshell-os feature \"default\"\n\
                    hardshell-os feature \"testing\" (*)\n";
        assert_eq!(
            testing_in_tree("hardshellite", tree)
                .map(|problem| problem.to_string())
                .as_deref(),
            Some(
                "a release build of `hardshellite` turns on `hardshell-os`'s `testing` feature, \
                 which adds the test fakes `MemVfs` and `FaultVfs`"
            )
        );
        let clean = "hardshellite v0.1.0 (/repo)\nhardshell-os feature \"default\"\n\
                     other feature \"testing\"\n";
        assert_eq!(testing_in_tree("hardshellite", clean), None);
    }

    fn scanned(src: &str) -> Vec<String> {
        scan("src/lib.rs", &tokenize(src).unwrap())
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn finds_cfg_test_in_code() {
        let src = "if cfg!(test) {}\nlet a = cfg!(not(test));\nlet b = cfg![any(unix, test)];\n\
                   let c = cfg! { test };\n";
        let problem = "`cfg!` names `test`, which makes code behave differently under test";
        assert_eq!(
            scanned(src),
            [
                format!("src/lib.rs:1: {problem}"),
                format!("src/lib.rs:2: {problem}"),
                format!("src/lib.rs:3: {problem}"),
                format!("src/lib.rs:4: {problem}"),
            ]
        );
    }

    #[test]
    fn ignores_test_attributes_comments_and_other_cfgs() {
        let src = "#[cfg(test)]\nmod tests {}\n#![cfg_attr(test, allow(x))]\n\
                   // cfg!(test)\nconst A: &str = \"cfg!(test)\";\n\
                   let a = cfg!(unix); let b = test;\nlet c = cfg!(any(unix)) && test();\n\
                   let d = cfg!;\nlet e = cfg!(feature = \"test\");\n";
        assert_eq!(scanned(src), Vec::<String>::new());
    }

    #[test]
    fn passes_the_real_workspace() {
        let problems: Vec<String> = run(&workspace::root())
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(problems, Vec::<String>::new());
    }

    /// A workspace with `hardshell-os` and the three released packages, where `hardshellite`
    /// has `dependency_tables`, and `hardshell-os`'s library has `os_root` after its attributes.
    fn released_workspace(name: &str, dependency_tables: &str, os_root: &str) -> fixture::TempDir {
        let os_lib = format!("{GOOD_LIB}{os_root}");
        fixture::workspace(
            name,
            &[
                Member {
                    dir: "os",
                    name: "hardshell-os",
                    tables: "[features]\ntesting = []\n",
                    root: ("src/lib.rs", &os_lib),
                },
                Member {
                    dir: "lite",
                    name: "hardshellite",
                    tables: dependency_tables,
                    root: ("src/lib.rs", GOOD_LIB),
                },
                Member {
                    dir: "shell",
                    name: "hardshell",
                    tables: "",
                    root: ("src/main.rs", GOOD_MAIN),
                },
                Member {
                    dir: "server",
                    name: "hardshelldb",
                    tables: "",
                    root: ("src/main.rs", GOOD_MAIN),
                },
            ],
        )
    }

    #[test]
    fn passes_the_testing_feature_in_dev_dependencies() {
        let dir = released_workspace(
            "release-dev",
            "[dependencies]\nhardshell-os = { path = \"../os\" }\n\n\
             [dev-dependencies]\nhardshell-os = { path = \"../os\", features = [\"testing\"] }\n",
            "",
        );
        let problems: Vec<String> = run(dir.path()).iter().map(ToString::to_string).collect();
        assert_eq!(problems, Vec::<String>::new());
    }

    #[test]
    fn fails_a_fixture_whose_release_build_has_the_testing_feature() {
        let dir = released_workspace(
            "release-testing",
            "[dependencies]\nhardshell-os = { path = \"../os\", features = [\"testing\"] }\n",
            "\npub fn in_tests() -> bool {\n    cfg!(test)\n}\n",
        );
        let problems: Vec<String> = run(dir.path()).iter().map(ToString::to_string).collect();
        assert_eq!(
            problems,
            [
                "a release build of `hardshellite` turns on `hardshell-os`'s `testing` feature, \
                 which adds the test fakes `MemVfs` and `FaultVfs`",
                "os/src/lib.rs:19: `cfg!` names `test`, which makes code behave differently \
                 under test",
            ]
        );
    }

    #[test]
    fn reports_a_rust_file_it_cannot_read() {
        let dir = released_workspace("release-unreadable", "", "");
        let path = dir.path().join("lite/src/latin1.rs");
        std::fs::write(&path, b"// caf\xe9\n").unwrap();
        let reason = std::fs::read_to_string(&path).unwrap_err().to_string();
        let problems: Vec<String> = run(dir.path()).iter().map(ToString::to_string).collect();
        assert_eq!(
            problems,
            [format!("lite/src/latin1.rs: can't read the file: {reason}")]
        );
    }
}
