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

//! `cargo xtask headers`: every Rust source file, every `Cargo.toml`, and every workflow in
//! `.github/workflows/` starts with the Apache-2.0 header from the appendix of `LICENSE`
//! (ADR-0020), in `//` comments for Rust and `#` comments for TOML and YAML.
//!
//! The copyright line may name any four-digit year; every other line must match character for
//! character. A line may end with `\r\n` instead of `\n`, because Git can check files out with
//! Windows line endings.

use std::fs;
use std::path::{Path, PathBuf};

use crate::problem::Problem;
use crate::workspace;

/// The copyright line's text before the year.
const COPYRIGHT_BEFORE: &str = "Copyright ";

/// The copyright line's text after the year.
const COPYRIGHT_AFTER: &str = " Joseph Anthony Abbott III";

/// The header's lines after the copyright line, without their comment marker.
const BODY: [&str; 12] = [
    "",
    "Licensed under the Apache License, Version 2.0 (the \"License\");",
    "you may not use this file except in compliance with the License.",
    "You may obtain a copy of the License at",
    "",
    "    http://www.apache.org/licenses/LICENSE-2.0",
    "",
    "Unless required by applicable law or agreed to in writing, software",
    "distributed under the License is distributed on an \"AS IS\" BASIS,",
    "WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.",
    "See the License for the specific language governing permissions and",
    "limitations under the License.",
];

/// The folder that holds the workflows, relative to the workspace root.
const WORKFLOWS: &str = ".github/workflows";

/// Runs the check on the workspace at `root`.
pub(crate) fn run(root: &Path) -> Vec<Problem> {
    let mut problems = Vec::new();
    let files = match workspace::files(root, |name| {
        workspace::is_rust(name) || name == "Cargo.toml"
    }) {
        Ok(files) => files,
        Err(found) => return found,
    };
    let mut checked: Vec<(PathBuf, &str)> = files
        .into_iter()
        .map(|path| {
            let marker = if path.extension().is_some_and(|extension| extension == "rs") {
                "//"
            } else {
                "#"
            };
            (path, marker)
        })
        .collect();
    match workflows(root) {
        Ok(workflows) => checked.extend(workflows.into_iter().map(|path| (path, "#"))),
        Err(problem) => problems.push(problem),
    }
    for (path, marker) in checked {
        let display = workspace::display(root, &path);
        match workspace::read(root, &path) {
            Ok(text) => problems.extend(check_text(&display, &text, marker)),
            Err(problem) => problems.push(problem),
        }
    }
    problems
}

/// Lists the workflow files, sorted, or none when the folder doesn't exist.
fn workflows(root: &Path) -> Result<Vec<PathBuf>, Problem> {
    let folder = root.join(WORKFLOWS);
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let cant_list = |error: std::io::Error| {
        Problem::in_file(WORKFLOWS, format!("can't list the folder: {error}"))
    };
    let mut found = Vec::new();
    for entry in fs::read_dir(&folder).map_err(cant_list)? {
        let path = entry.map_err(cant_list)?.path();
        let is_yaml = path
            .extension()
            .is_some_and(|extension| extension == "yml" || extension == "yaml");
        if is_yaml {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}

/// Checks that `text` starts with the header, each line behind `marker`, and returns a problem
/// at the first line that differs.
pub(crate) fn check_text(display: &str, text: &str, marker: &str) -> Option<Problem> {
    let mut lines = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line));
    let first = lines.next().unwrap_or_default();
    if !is_copyright_line(first, marker) {
        return Some(mismatch(
            display,
            1,
            &format!("{marker} {COPYRIGHT_BEFORE}<year>{COPYRIGHT_AFTER}"),
            Some(first),
        ));
    }
    for (index, body) in BODY.iter().enumerate() {
        let expected = if body.is_empty() {
            marker.to_owned()
        } else {
            format!("{marker} {body}")
        };
        let actual = lines.next();
        if actual != Some(expected.as_str()) {
            return Some(mismatch(display, index + 2, &expected, actual));
        }
    }
    None
}

fn is_copyright_line(line: &str, marker: &str) -> bool {
    let Some(rest) = line
        .strip_prefix(marker)
        .and_then(|rest| rest.strip_prefix(' '))
        .and_then(|rest| rest.strip_prefix(COPYRIGHT_BEFORE))
    else {
        return false;
    };
    let Some((year, after)) = rest.split_at_checked(4) else {
        return false;
    };
    year.bytes().all(|byte| byte.is_ascii_digit()) && after == COPYRIGHT_AFTER
}

fn mismatch(display: &str, line: usize, expected: &str, actual: Option<&str>) -> Problem {
    let found = match actual {
        Some(actual) => format!("`{actual}`"),
        None => "the end of the file".to_owned(),
    };
    Problem::at_line(
        display,
        line,
        format!("the license header (ADR-0020) needs `{expected}` here, but found {found}"),
    )
}

#[cfg(test)]
mod tests {
    use super::{check_text, run};
    use crate::fixture::{self, GOOD_LIB, Member, RUST_HEADER};
    use crate::workspace;

    fn problem(text: &str, marker: &str) -> Option<String> {
        check_text("f", text, marker).map(|problem| problem.to_string())
    }

    #[test]
    fn accepts_the_header_in_both_comment_styles() {
        assert_eq!(
            problem(&format!("{RUST_HEADER}\nfn main() {{}}\n"), "//"),
            None
        );
        assert_eq!(problem(&fixture::hash_header(), "#"), None);
    }

    #[test]
    fn accepts_any_four_digit_year_and_windows_line_endings() {
        assert_eq!(problem(&RUST_HEADER.replace("2026", "2031"), "//"), None);
        assert_eq!(problem(&RUST_HEADER.replace('\n', "\r\n"), "//"), None);
    }

    #[test]
    fn rejects_a_file_without_the_header() {
        assert_eq!(
            problem("fn main() {}\n", "//").as_deref(),
            Some(
                "f:1: the license header (ADR-0020) needs `// Copyright <year> Joseph Anthony \
                 Abbott III` here, but found `fn main() {}`"
            )
        );
        assert_eq!(
            problem("", "#").as_deref(),
            Some(
                "f:1: the license header (ADR-0020) needs `# Copyright <year> Joseph Anthony \
                 Abbott III` here, but found ``"
            )
        );
    }

    #[test]
    fn rejects_a_malformed_copyright_line() {
        for line in [
            "// Copyright 26 Joseph Anthony Abbott III",
            "// Copyright 20266 Joseph Anthony Abbott III",
            "// Copyright 2026 Someone Else",
            "//Copyright 2026 Joseph Anthony Abbott III",
            "# Copyright 2026 Joseph Anthony Abbott III",
            "// Copyright 2O26 Joseph Anthony Abbott III",
            "// Copyright 2026",
            "// Copyright é2026 Joseph Anthony Abbott III",
        ] {
            let text = RUST_HEADER.replacen("// Copyright 2026 Joseph Anthony Abbott III", line, 1);
            assert_eq!(
                problem(&text, "//"),
                Some(format!(
                    "f:1: the license header (ADR-0020) needs `// Copyright <year> Joseph \
                     Anthony Abbott III` here, but found `{line}`"
                )),
                "{line}"
            );
        }
    }

    #[test]
    fn rejects_an_altered_line() {
        let text = RUST_HEADER.replace("Version 2.0", "Version 2.1");
        assert_eq!(
            problem(&text, "//").as_deref(),
            Some(
                "f:3: the license header (ADR-0020) needs `// Licensed under the Apache \
                 License, Version 2.0 (the \"License\");` here, but found `// Licensed under the \
                 Apache License, Version 2.1 (the \"License\");`"
            )
        );
        let text = RUST_HEADER.replacen("//\n", "// \n", 1);
        assert_eq!(
            problem(&text, "//").as_deref(),
            Some("f:2: the license header (ADR-0020) needs `//` here, but found `// `")
        );
    }

    #[test]
    fn rejects_a_truncated_header() {
        let text: String = RUST_HEADER
            .lines()
            .take(5)
            .map(|line| format!("{line}\n"))
            .collect();
        assert_eq!(
            problem(text.trim_end(), "//").as_deref(),
            Some(
                "f:6: the license header (ADR-0020) needs `//` here, but found the end of the file"
            )
        );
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
    fn fails_a_fixture_with_missing_and_altered_headers() {
        let dir = fixture::workspace(
            "headers",
            &[Member {
                dir: "a",
                name: "a",
                tables: "",
                root: ("src/lib.rs", GOOD_LIB),
            }],
        );
        dir.write("a/src/bare.rs", "fn f() {}\n");
        dir.write("a/src/year.rs", &RUST_HEADER.replace("2026", "twenty-six"));
        dir.write(".github/workflows/ci.yml", "name: CI\n");
        dir.write(".github/workflows/ok.yaml", &fixture::hash_header());
        dir.write(".github/workflows/notes.txt", "not a workflow\n");
        let problems: Vec<String> = run(dir.path()).iter().map(ToString::to_string).collect();
        assert_eq!(
            problems,
            [
                "a/src/bare.rs:1: the license header (ADR-0020) needs `// Copyright <year> \
                 Joseph Anthony Abbott III` here, but found `fn f() {}`",
                "a/src/year.rs:1: the license header (ADR-0020) needs `// Copyright <year> \
                 Joseph Anthony Abbott III` here, but found `// Copyright twenty-six Joseph \
                 Anthony Abbott III`",
                ".github/workflows/ci.yml:1: the license header (ADR-0020) needs `# Copyright \
                 <year> Joseph Anthony Abbott III` here, but found `name: CI`",
            ]
        );
    }
}
