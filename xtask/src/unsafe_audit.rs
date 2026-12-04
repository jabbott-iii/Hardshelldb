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

//! `cargo xtask unsafe-audit`: no `unsafe` code anywhere, and every crate forbids it
//! (ADR-0005).
//!
//! The compiler already rejects `unsafe` in a crate that forbids it, so this check guards the
//! guard: it fails when a crate root loses its `#![forbid(unsafe_code)]`, when a manifest stops
//! inheriting the workspace's lints, and when the word `unsafe` appears in code at all, found
//! with the [`lexer`] so comments and strings that mention it don't count.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::lexer::{self, Token};
use crate::metadata::Metadata;
use crate::problem::Problem;
use crate::workspace;

/// The attribute every crate root starts with, written as its tokens' text without spaces.
const FORBID: &str = "forbid(unsafe_code)";

/// The attribute that extends the rule to a library's doc tests.
const FORBID_IN_DOC_TESTS: &str = "doc(test(attr(forbid(unsafe_code))))";

/// Runs the check on the workspace at `root`.
pub(crate) fn run(root: &Path) -> Vec<Problem> {
    let metadata = match Metadata::load(root) {
        Ok(metadata) => metadata,
        Err(problem) => return vec![problem],
    };
    let files = match workspace::files(root, workspace::is_rust) {
        Ok(files) => files,
        Err(problems) => return problems,
    };
    let mut problems = Vec::new();
    for path in &files {
        let display = workspace::display(root, path);
        match workspace::read(root, path) {
            Ok(text) => match lexer::tokenize(&text) {
                Ok(tokens) => problems.extend(scan(&display, &tokens)),
                Err(error) => problems.push(lex_problem(&display, error)),
            },
            Err(problem) => problems.push(problem),
        }
    }
    let walked: BTreeSet<&PathBuf> = files.iter().collect();
    for package in metadata.members() {
        for target in &package.targets {
            let display = metadata.display(&target.src_path);
            let text = match workspace::read(root, &target.src_path) {
                Ok(text) => text,
                Err(problem) => {
                    problems.push(problem);
                    continue;
                }
            };
            match lexer::tokenize(&text) {
                Ok(tokens) => {
                    problems.extend(check_root(&display, &tokens, target.is_library()));
                }
                // The walk already reported a file it found that doesn't lex.
                Err(_) if walked.contains(&target.src_path) => {}
                Err(error) => problems.push(lex_problem(&display, error)),
            }
        }
    }
    let manifest = root.join("Cargo.toml");
    match workspace::read(root, &manifest) {
        Ok(text) => problems.extend(check_workspace_manifest(&text)),
        Err(problem) => problems.push(problem),
    }
    for package in metadata.members() {
        let display = metadata.display(&package.manifest_path);
        match workspace::read(root, &package.manifest_path) {
            Ok(text) => problems.extend(check_member_manifest(&display, &text)),
            Err(problem) => problems.push(problem),
        }
    }
    problems
}

/// The problem for a file the lexer couldn't read.
pub(crate) fn lex_problem(display: &str, error: lexer::LexError) -> Problem {
    Problem::at_line(
        display,
        error.line,
        format!("can't read the file as Rust: {}", error.reason),
    )
}

/// Reports every `unsafe` token in a file's code.
pub(crate) fn scan(display: &str, tokens: &[Token<'_>]) -> Vec<Problem> {
    tokens
        .iter()
        .filter(|token| token.is_ident("unsafe"))
        .map(|token| {
            Problem::at_line(
                display,
                token.line,
                "`unsafe` outside a comment or a literal",
            )
        })
        .collect()
}

/// Returns the inner attributes at the start of a file, such as `#![forbid(unsafe_code)]`,
/// each as its tokens' text without spaces: `forbid(unsafe_code)`.
///
/// Only these apply to the whole crate. An inner attribute after the first item, such as one
/// inside an inline `mod`, applies to less, so it doesn't count.
fn leading_inner_attributes(tokens: &[Token<'_>]) -> Vec<String> {
    let mut attributes = Vec::new();
    let mut index = 0;
    while let [hash, bang, open, ..] = tokens.get(index..).unwrap_or_default() {
        if !(hash.is_punct('#') && bang.is_punct('!') && open.is_punct('[')) {
            break;
        }
        let mut depth = 0_usize;
        let mut text = String::new();
        let mut end = None;
        for (offset, token) in tokens.iter().enumerate().skip(index + 3) {
            if token.is_punct('[') {
                depth += 1;
            } else if token.is_punct(']') {
                if depth == 0 {
                    end = Some(offset);
                    break;
                }
                depth -= 1;
            }
            text.push_str(token.text);
        }
        let Some(end) = end else {
            break;
        };
        attributes.push(text);
        index = end + 1;
    }
    attributes
}

/// Checks that a crate root forbids `unsafe` code before its first item, and, for a library,
/// in its doc tests too.
pub(crate) fn check_root(display: &str, tokens: &[Token<'_>], library: bool) -> Vec<Problem> {
    let attributes = leading_inner_attributes(tokens);
    let mut problems = Vec::new();
    if !attributes.iter().any(|attribute| attribute == FORBID) {
        problems.push(Problem::in_file(
            display,
            "crate root without `#![forbid(unsafe_code)]` before its first item",
        ));
    }
    if library
        && !attributes
            .iter()
            .any(|attribute| attribute == FORBID_IN_DOC_TESTS)
    {
        problems.push(Problem::in_file(
            display,
            "library root without `#![doc(test(attr(forbid(unsafe_code))))]` before its first \
             item",
        ));
    }
    problems
}

/// One `key = value` line of a manifest, with the table it is in.
struct Setting<'a> {
    table: &'a str,
    key: &'a str,
    value: &'a str,
}

/// Reads the `key = value` lines of a TOML manifest, each with its table, as far as the checks
/// need: one setting per line, comments removed. Lines that continue a multi-line array or
/// string aren't settings of their own and are skipped.
fn settings(text: &str) -> Vec<Setting<'_>> {
    let mut table = "";
    let mut found = Vec::new();
    for line in text.lines() {
        let line = without_comment(line).trim();
        if let Some(header) = line.strip_prefix('[') {
            let header = header.trim_start_matches('[');
            table = header.split(']').next().unwrap_or_default().trim();
        } else if let Some((key, value)) = line.split_once('=') {
            found.push(Setting {
                table,
                key: key.trim(),
                value: value.trim(),
            });
        }
    }
    found
}

/// Cuts a TOML line at a `#` that isn't inside a basic (`"…"`) or literal (`'…'`) string.
fn without_comment(line: &str) -> &str {
    let mut quote = None;
    let mut escaped = false;
    for (index, c) in line.char_indices() {
        match quote {
            Some('"') if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' => return &line[..index],
            None => {}
        }
    }
    line
}

/// Checks that the root manifest forbids `unsafe` code for every member.
pub(crate) fn check_workspace_manifest(text: &str) -> Option<Problem> {
    let forbids = settings(text).iter().any(|setting| {
        setting.table == "workspace.lints.rust"
            && setting.key == "unsafe_code"
            && setting.value == "\"forbid\""
    });
    (!forbids).then(|| {
        Problem::in_file(
            "Cargo.toml",
            "`[workspace.lints.rust]` doesn't set `unsafe_code = \"forbid\"`",
        )
    })
}

/// Checks that a member's manifest inherits the workspace's lints.
pub(crate) fn check_member_manifest(display: &str, text: &str) -> Option<Problem> {
    let inherits = settings(text).iter().any(|setting| {
        setting.table == "lints" && setting.key == "workspace" && setting.value == "true"
    });
    (!inherits).then(|| {
        Problem::in_file(
            display,
            "no `[lints]` table with `workspace = true`, so the package doesn't inherit the \
             workspace's lints",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{check_member_manifest, check_root, check_workspace_manifest, run, scan};
    use crate::fixture::{self, GOOD_LIB, GOOD_MAIN, Member};
    use crate::lexer::tokenize;
    use crate::workspace;

    fn scanned(src: &str) -> Vec<String> {
        scan("src/lib.rs", &tokenize(src).unwrap())
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn finds_unsafe_in_code() {
        let src = "fn a() {\n    unsafe { b() }\n}\nunsafe fn c() {}\nunsafe impl Send for D {}\n";
        assert_eq!(
            scanned(src),
            [
                "src/lib.rs:2: `unsafe` outside a comment or a literal",
                "src/lib.rs:4: `unsafe` outside a comment or a literal",
                "src/lib.rs:5: `unsafe` outside a comment or a literal",
            ]
        );
    }

    #[test]
    fn ignores_unsafe_in_comments_literals_and_names() {
        let src = r####"
            // unsafe { }
            /* outer /* unsafe */ unsafe */
            /// unsafe
            const A: &str = "unsafe { }";
            const B: &str = r#"unsafe "quoted" { }"#;
            const C: &[u8] = b"unsafe";
            #![forbid(unsafe_code)]
            fn f<'unsafe_name>() {}
            let r#unsafe = 1;
        "####;
        assert_eq!(scanned(src), Vec::<String>::new());
    }

    fn root_problems(src: &str, library: bool) -> Vec<String> {
        check_root("src/lib.rs", &tokenize(src).unwrap(), library)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    const NO_FORBID: &str =
        "src/lib.rs: crate root without `#![forbid(unsafe_code)]` before its first item";
    const NO_DOC_TESTS: &str = "src/lib.rs: library root without \
        `#![doc(test(attr(forbid(unsafe_code))))]` before its first item";

    #[test]
    fn accepts_roots_that_forbid_unsafe() {
        assert_eq!(root_problems(GOOD_LIB, true), Vec::<String>::new());
        assert_eq!(root_problems(GOOD_MAIN, false), Vec::<String>::new());
        let spaced =
            "//! Docs.\n#![ forbid ( unsafe_code ) ]\n#![doc(test(attr(forbid(unsafe_code))))]\n";
        assert_eq!(root_problems(spaced, true), Vec::<String>::new());
    }

    #[test]
    fn rejects_a_root_without_the_attributes() {
        assert_eq!(root_problems("fn main() {}\n", false), [NO_FORBID]);
        assert_eq!(
            root_problems("pub fn f() {}\n", true),
            [NO_FORBID, NO_DOC_TESTS]
        );
        assert_eq!(
            root_problems("#![forbid(unsafe_code)]\n", true),
            [NO_DOC_TESTS]
        );
    }

    #[test]
    fn rejects_an_attribute_that_comes_too_late_or_too_weak() {
        assert_eq!(
            root_problems("mod inner {\n    #![forbid(unsafe_code)]\n}\n", false),
            [NO_FORBID]
        );
        assert_eq!(
            root_problems("fn f() {}\n#![forbid(unsafe_code)]\n", false),
            [NO_FORBID]
        );
        assert_eq!(root_problems("#![deny(unsafe_code)]\n", false), [NO_FORBID]);
        assert_eq!(root_problems("#![forbid(unsafe_code\n", false), [NO_FORBID]);
        assert_eq!(
            root_problems("// #![forbid(unsafe_code)]\n", false),
            [NO_FORBID]
        );
    }

    #[test]
    fn reads_attributes_after_other_inner_attributes() {
        let src =
            "#![doc = \"x\"]\n#![cfg_attr(docsrs, feature(doc_cfg))]\n#![forbid(unsafe_code)]\n";
        assert_eq!(root_problems(src, false), Vec::<String>::new());
    }

    const WORKSPACE_PROBLEM: &str =
        "Cargo.toml: `[workspace.lints.rust]` doesn't set `unsafe_code = \"forbid\"`";

    #[test]
    fn checks_the_workspace_manifest() {
        let good = "[workspace]\nmembers = [\n    \"a\", # the first\n]\n\n\
                    [workspace.lints.rust]\n# No `unsafe` code.\nunsafe_code = \"forbid\" # ADR-0005\n";
        assert_eq!(check_workspace_manifest(good), None);
        for bad in [
            "[workspace.lints.rust]\nunsafe_code = \"warn\"\n",
            "[workspace.lints.rust]\n# unsafe_code = \"forbid\"\n",
            "[workspace.lints.clippy]\nunsafe_code = \"forbid\"\n",
            "[workspace]\n",
        ] {
            assert_eq!(
                check_workspace_manifest(bad)
                    .map(|problem| problem.to_string())
                    .as_deref(),
                Some(WORKSPACE_PROBLEM),
                "{bad}"
            );
        }
    }

    #[test]
    fn checks_member_manifests() {
        let good = "[package]\nname = \"a\"\ndescription = \"has a # sign\"\n\n[lints]\nworkspace = true\n";
        assert_eq!(check_member_manifest("a/Cargo.toml", good), None);
        for bad in [
            "[package]\nname = \"a\"\n",
            "[lints]\nworkspace = false\n",
            "[lints.rust]\nworkspace = true\n",
            "[package]\nworkspace = true\n",
            "[package]\nname = 'it''s # not' \n[lints]\n# workspace = true\n",
        ] {
            assert_eq!(
                check_member_manifest("a/Cargo.toml", bad)
                    .map(|problem| problem.to_string())
                    .as_deref(),
                Some(
                    "a/Cargo.toml: no `[lints]` table with `workspace = true`, so the package \
                     doesn't inherit the workspace's lints"
                ),
                "{bad}"
            );
        }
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
    fn fails_a_fixture_with_unsafe_code_and_missing_guards() {
        let dir = fixture::workspace(
            "unsafe-audit",
            &[
                Member {
                    dir: "good",
                    name: "good",
                    tables: "[lints]\nworkspace = true\n",
                    root: ("src/lib.rs", GOOD_LIB),
                },
                Member {
                    dir: "bad",
                    name: "bad",
                    tables: "",
                    root: (
                        "src/lib.rs",
                        "#![forbid(unsafe_code)]\n\nmod code;\nmod words;\n",
                    ),
                },
            ],
        );
        dir.write(
            "bad/src/code.rs",
            "pub(crate) fn f() {\n    unsafe { g() }\n}\n",
        );
        dir.write(
            "bad/src/words.rs",
            "// unsafe\npub(crate) const A: &str = r#\"unsafe { }\"#;\n",
        );
        dir.write("bad/src/broken.rs", "/* unsafe\n");
        let problems: Vec<String> = run(dir.path()).iter().map(ToString::to_string).collect();
        assert_eq!(
            problems,
            [
                "bad/src/broken.rs:1: can't read the file as Rust: unterminated block comment",
                "bad/src/code.rs:2: `unsafe` outside a comment or a literal",
                "bad/src/lib.rs: library root without `#![doc(test(attr(forbid(unsafe_code))))]` \
                 before its first item",
                "bad/Cargo.toml: no `[lints]` table with `workspace = true`, so the package \
                 doesn't inherit the workspace's lints",
            ]
        );
    }
}
