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

//! `cargo xtask layers`: every package's dependencies must match its row of the dependency
//! matrix in `docs/01-architecture.md`.
//!
//! The matrix sorts the workspace into layers, and a crate may use only the crates its row
//! names, each in a lower layer, so the engine's layers depend one way only. The check reads
//! the table under `### Dependency matrix` and compares it with every manifest, as
//! `cargo metadata` reports them. Each problem names the package, the dependency, and the
//! table's line.

use std::path::Path;

use crate::metadata::{Dependency, DependencyKind, Metadata};
use crate::problem::Problem;
use crate::workspace;

/// The document that holds the matrix, relative to the workspace root.
pub(crate) const ARCHITECTURE: &str = "docs/01-architecture.md";

const HEADING: &str = "### Dependency matrix";
const COLUMNS: [&str; 4] = ["Package", "Path", "Layer", "May depend on"];

/// Packages that nothing may depend on, besides binaries: the tools.
const TOOLS: [&str; 2] = ["xtask", "hardshell-bench"];

/// Runs the check on the workspace at `root`.
pub(crate) fn run(root: &Path) -> Vec<Problem> {
    let text = match workspace::read(root, &root.join(ARCHITECTURE)) {
        Ok(text) => text,
        Err(problem) => return vec![problem],
    };
    let matrix = match Matrix::parse(&text) {
        Ok(matrix) => matrix,
        Err(problems) => return problems,
    };
    match Metadata::load(root) {
        Ok(metadata) => check(&matrix, &metadata),
        Err(problem) => vec![problem],
    }
}

/// A row's layer: a number, where lower layers sit under higher ones, or `tool`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layer {
    Number(u32),
    Tool,
}

impl Layer {
    fn describe(self) -> String {
        match self {
            Layer::Number(number) => format!("layer {number}"),
            Layer::Tool => "the tool layer".to_owned(),
        }
    }
}

/// What a row's "May depend on" cell allows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Allowed {
    /// The packages named, each in backticks; none when the cell is empty.
    Names(Vec<String>),
    /// `any package above`: every package in an earlier row.
    Above,
    /// `any package in layers A–B`: every package whose layer is in the range.
    Layers(u32, u32),
}

/// One row of the matrix.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    /// The line it is on, counted from 1.
    line: usize,
    package: String,
    path: String,
    layer: Layer,
    allowed: Allowed,
}

/// The dependency matrix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Matrix {
    /// The line of the `### Dependency matrix` heading.
    heading_line: usize,
    rows: Vec<Row>,
}

impl Matrix {
    /// Reads the table under `### Dependency matrix` in `text`.
    ///
    /// # Errors
    ///
    /// One problem, from [`find_table`], when the heading or the table is missing or its first
    /// two lines are wrong. Otherwise one problem for each row that can't be read or that names
    /// a package a second time.
    pub(crate) fn parse(text: &str) -> Result<Matrix, Vec<Problem>> {
        let lines: Vec<&str> = text.lines().collect();
        let (heading, header) = find_table(&lines).map_err(|problem| vec![problem])?;
        let mut rows: Vec<Row> = Vec::new();
        let mut problems = Vec::new();
        // The rows start after the header and its separator line, which `find_table` checked.
        for (offset, text) in lines[header + 2..].iter().enumerate() {
            if !text.starts_with('|') {
                break;
            }
            let line = header + 3 + offset;
            match parse_row(line, text) {
                Ok(row) if rows.iter().any(|other| other.package == row.package) => {
                    problems.push(Problem::at_line(
                        ARCHITECTURE,
                        line,
                        format!("`{}` has a second row", row.package),
                    ))
                }
                Ok(row) => rows.push(row),
                Err(problem) => problems.push(problem),
            }
        }
        if problems.is_empty() {
            Ok(Matrix {
                heading_line: heading + 1,
                rows,
            })
        } else {
            Err(problems)
        }
    }

    fn row(&self, package: &str) -> Option<&Row> {
        self.rows.iter().find(|row| row.package == package)
    }

    /// Whether the row at `index` allows a dependency on `name`.
    fn allows(&self, index: usize, name: &str) -> bool {
        let Some(row) = self.rows.get(index) else {
            return false;
        };
        match &row.allowed {
            Allowed::Names(names) => names.iter().any(|allowed| allowed == name),
            Allowed::Above => self.rows[..index].iter().any(|row| row.package == name),
            Allowed::Layers(low, high) => self.rows.iter().any(|row| {
                row.package == name
                    && matches!(row.layer, Layer::Number(layer) if (*low..=*high).contains(&layer))
            }),
        }
    }
}

/// Finds the table under the `### Dependency matrix` heading in `lines`, and checks its header
/// and the separator line after it. Returns the indexes in `lines` of the heading and of the
/// table's header, so the rows start two lines after the header.
///
/// # Errors
///
/// A problem when the heading or the table is missing, when the header doesn't name the
/// expected columns, or when the separator line after it is missing or malformed.
fn find_table(lines: &[&str]) -> Result<(usize, usize), Problem> {
    let Some(heading) = lines.iter().position(|line| line.trim() == HEADING) else {
        return Err(Problem::in_file(
            ARCHITECTURE,
            format!("no `{HEADING}` heading"),
        ));
    };
    let mut index = heading + 1;
    while let Some(line) = lines.get(index) {
        if line.starts_with('|') || line.starts_with('#') {
            break;
        }
        index += 1;
    }
    if !lines.get(index).is_some_and(|line| line.starts_with('|')) {
        return Err(Problem::at_line(
            ARCHITECTURE,
            heading + 1,
            "no table under the heading",
        ));
    }
    if cells(lines[index]).as_deref() != Some(&COLUMNS[..]) {
        return Err(Problem::at_line(
            ARCHITECTURE,
            index + 1,
            format!("the table's columns must be `{}`", COLUMNS.join(" | ")),
        ));
    }
    let separator = lines.get(index + 1).and_then(|line| cells(line));
    let is_separator = separator.is_some_and(|cells| {
        cells.len() == COLUMNS.len()
            && cells
                .iter()
                .all(|cell| cell.contains('-') && cell.chars().all(|c| c == '-' || c == ':'))
    });
    if !is_separator {
        return Err(Problem::at_line(
            ARCHITECTURE,
            index + 2,
            "expected the table's separator line after its header",
        ));
    }
    Ok((heading, index))
}

/// Splits a table line into its trimmed cells, or returns `None` if it doesn't start and end
/// with `|`.
fn cells(line: &str) -> Option<Vec<&str>> {
    let inner = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    Some(inner.split('|').map(str::trim).collect())
}

/// Returns the text inside a cell written as one piece of code, such as `` `hardshell-core` ``.
fn code(cell: &str) -> Option<&str> {
    let inner = cell.strip_prefix('`')?.strip_suffix('`')?;
    (!inner.is_empty() && !inner.contains('`')).then_some(inner)
}

fn parse_row(line: usize, text: &str) -> Result<Row, Problem> {
    let problem = |message: String| Problem::at_line(ARCHITECTURE, line, message);
    let Some(cells) = cells(text) else {
        return Err(problem(
            "a table row must start and end with `|`".to_owned(),
        ));
    };
    let [package, path, layer, allowed] = cells[..] else {
        return Err(problem(format!(
            "expected {} cells, found {}",
            COLUMNS.len(),
            cells.len()
        )));
    };
    let package = code(package)
        .ok_or_else(|| problem(format!("the package `{package}` isn't in backticks")))?;
    let path =
        code(path).ok_or_else(|| problem(format!("the path `{path}` isn't in backticks")))?;
    let layer = match layer {
        "tool" => Layer::Tool,
        number => Layer::Number(
            number
                .parse()
                .map_err(|_| problem(format!("the layer `{number}` isn't a number or `tool`")))?,
        ),
    };
    let allowed = parse_allowed(allowed).ok_or_else(|| {
        problem(format!(
            "can't read `{allowed}`: expected package names in backticks, `any package above`, \
             or `any package in layers A–B`"
        ))
    })?;
    Ok(Row {
        line,
        package: package.to_owned(),
        path: path.to_owned(),
        layer,
        allowed,
    })
}

fn parse_allowed(cell: &str) -> Option<Allowed> {
    if cell.is_empty() {
        return Some(Allowed::Names(Vec::new()));
    }
    if cell == "any package above" {
        return Some(Allowed::Above);
    }
    if let Some(range) = cell.strip_prefix("any package in layers ") {
        let (low, high) = range.split_once(['–', '-'])?;
        let (low, high) = (low.parse().ok()?, high.parse().ok()?);
        return (low <= high).then_some(Allowed::Layers(low, high));
    }
    cell.split(',')
        .map(|name| code(name.trim()).map(str::to_owned))
        .collect::<Option<Vec<_>>>()
        .map(Allowed::Names)
}

/// Compares the matrix with the workspace.
pub(crate) fn check(matrix: &Matrix, metadata: &Metadata) -> Vec<Problem> {
    let mut problems = Vec::new();
    for row in &matrix.rows {
        match metadata.member(&row.package) {
            None => problems.push(Problem::at_line(
                ARCHITECTURE,
                row.line,
                format!("`{}` is in the table but not in the workspace", row.package),
            )),
            Some(package) => {
                let actual = metadata.display(package.dir());
                if actual != row.path {
                    problems.push(Problem::at_line(
                        ARCHITECTURE,
                        row.line,
                        format!(
                            "`{}` is in `{actual}`, not in `{}` as the table says",
                            row.package, row.path
                        ),
                    ));
                }
            }
        }
    }
    for package in metadata.members() {
        if matrix.row(&package.name).is_none() {
            problems.push(Problem::at_line(
                ARCHITECTURE,
                matrix.heading_line,
                format!(
                    "`{}` (`{}`) is in the workspace but not in the table",
                    package.name,
                    metadata.display(package.dir())
                ),
            ));
        }
    }
    for (index, row) in matrix.rows.iter().enumerate() {
        let Some(package) = metadata.member(&row.package) else {
            continue;
        };
        for dependency in &package.dependencies {
            if let Some(message) = check_edge(matrix, index, dependency, metadata) {
                problems.push(Problem::at_line(ARCHITECTURE, row.line, message));
            }
        }
    }
    problems
}

/// Checks one dependency of the package in the row at `index`, and returns what is wrong with
/// it, if anything.
fn check_edge(
    matrix: &Matrix,
    index: usize,
    dependency: &Dependency,
    metadata: &Metadata,
) -> Option<String> {
    let row = matrix.rows.get(index)?;
    let from = &row.package;
    let to = &dependency.name;
    let verb = match dependency.kind {
        DependencyKind::Normal => "depends on",
        DependencyKind::Build => "has a build dependency on",
        DependencyKind::Dev => "has a dev dependency on",
    };
    let target = metadata.member(to);
    if let Some(target) = target
        && (TOOLS.contains(&to.as_str()) || !target.has_library())
    {
        return Some(format!(
            "`{from}` {verb} `{to}`, but no package may depend on `xtask`, \
             `hardshell-bench`, or a binary"
        ));
    }
    let testing_fakes = dependency.kind == DependencyKind::Dev
        && to == "hardshell-os"
        && dependency
            .features
            .iter()
            .any(|feature| feature == "testing");
    if testing_fakes {
        return None;
    }
    if !matrix.allows(index, to) {
        let tests_may = if dependency.kind == DependencyKind::Dev {
            "; tests may also use `hardshell-os` with its `testing` feature"
        } else {
            ""
        };
        return Some(format!(
            "`{from}` {verb} `{to}`, which its row doesn't allow{tests_may}"
        ));
    }
    let (Layer::Number(own), Some(_)) = (row.layer, target) else {
        return None;
    };
    let their = matrix.row(to)?.layer;
    match their {
        Layer::Number(layer) if layer < own => None,
        Layer::Number(_) | Layer::Tool => Some(format!(
            "`{from}` (layer {own}) {verb} `{to}` ({}), which isn't in a lower layer",
            their.describe()
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Allowed, Layer, Matrix, check, run};
    use crate::fixture::{self, GOOD_LIB, GOOD_MAIN, Member};
    use crate::metadata::{Dependency, DependencyKind, Metadata, Package, Target};
    use crate::workspace;

    const HEADER: &str = "# Architecture\n\n### Dependency matrix\n\n\
        | Package | Path | Layer | May depend on |\n| :- | :- | :- | :- |\n";

    /// A matrix whose rows are written after the header, from line 7 on.
    fn matrix(rows: &str) -> Matrix {
        Matrix::parse(&format!("{HEADER}{rows}\nAfter the table.\n")).unwrap()
    }

    const ROWS: &str = "\
| `core` | `crates/core` | 0 | `nadir-core` |
| `os` | `crates/os` | 1 | `core` |
| `storage` | `crates/storage` | 2 | `core`, `os` |
| `app` | `apps/app` | 3 | `core`, `storage` |
| `xtask` | `xtask` | tool | any package above |
| `bench` | `bench` | tool | any package in layers 0–2 |";

    fn package(
        name: &str,
        dir: &str,
        library: bool,
        deps: &[(&str, DependencyKind, &[&str])],
    ) -> Package {
        let kind = if library { "lib" } else { "bin" };
        Package {
            id: format!("{name}@0.1.0"),
            name: name.to_owned(),
            version: "0.1.0".to_owned(),
            source: None,
            manifest_path: PathBuf::from(format!("/repo/{dir}/Cargo.toml")),
            dependencies: deps
                .iter()
                .map(|&(name, kind, features)| Dependency {
                    name: name.to_owned(),
                    kind,
                    features: features.iter().map(|&feature| feature.to_owned()).collect(),
                })
                .collect(),
            targets: vec![Target {
                kinds: vec![kind.to_owned()],
                src_path: PathBuf::from(format!("/repo/{dir}/src/lib.rs")),
            }],
        }
    }

    /// The workspace that `ROWS` describes, with `app`'s and `storage`'s dependencies replaced.
    fn workspace_with(
        storage: &[(&str, DependencyKind, &[&str])],
        app: &[(&str, DependencyKind, &[&str])],
    ) -> Metadata {
        use DependencyKind::Normal;
        let packages = vec![
            package("core", "crates/core", true, &[("nadir-core", Normal, &[])]),
            package("os", "crates/os", true, &[("core", Normal, &[])]),
            package("storage", "crates/storage", true, storage),
            package("app", "apps/app", false, app),
            package(
                "xtask",
                "xtask",
                false,
                &[("core", Normal, &[]), ("storage", Normal, &[])],
            ),
            package("bench", "bench", true, &[("storage", Normal, &[])]),
        ];
        Metadata {
            root: PathBuf::from("/repo"),
            members: packages.iter().map(|package| package.id.clone()).collect(),
            packages,
        }
    }

    fn problems(
        storage: &[(&str, DependencyKind, &[&str])],
        app: &[(&str, DependencyKind, &[&str])],
    ) -> Vec<String> {
        check(&matrix(ROWS), &workspace_with(storage, app))
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    const NONE: &[(&str, DependencyKind, &[&str])] = &[];

    #[test]
    fn reads_every_form_of_cell() {
        let matrix = matrix(ROWS);
        let read: Vec<(usize, &str, &str, Layer, &Allowed)> = matrix
            .rows
            .iter()
            .map(|row| {
                (
                    row.line,
                    row.package.as_str(),
                    row.path.as_str(),
                    row.layer,
                    &row.allowed,
                )
            })
            .collect();
        let names =
            |names: &[&str]| Allowed::Names(names.iter().map(|&name| name.to_owned()).collect());
        assert_eq!(
            read,
            [
                (
                    7,
                    "core",
                    "crates/core",
                    Layer::Number(0),
                    &names(&["nadir-core"])
                ),
                (8, "os", "crates/os", Layer::Number(1), &names(&["core"])),
                (
                    9,
                    "storage",
                    "crates/storage",
                    Layer::Number(2),
                    &names(&["core", "os"])
                ),
                (
                    10,
                    "app",
                    "apps/app",
                    Layer::Number(3),
                    &names(&["core", "storage"])
                ),
                (11, "xtask", "xtask", Layer::Tool, &Allowed::Above),
                (12, "bench", "bench", Layer::Tool, &Allowed::Layers(0, 2)),
            ]
        );
        assert_eq!(matrix.heading_line, 3);
    }

    #[test]
    fn passes_a_workspace_that_matches() {
        use DependencyKind::Normal;
        assert_eq!(
            problems(
                &[("core", Normal, &[]), ("os", Normal, &[])],
                &[("storage", Normal, &[])]
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn rejects_a_dependency_the_row_does_not_name() {
        use DependencyKind::{Build, Normal};
        assert_eq!(
            problems(&[("app", Normal, &[]), ("nadir-core", Build, &[])], NONE),
            [
                "docs/01-architecture.md:9: `storage` depends on `app`, but no package may \
                 depend on `xtask`, `hardshell-bench`, or a binary",
                "docs/01-architecture.md:9: `storage` has a build dependency on `nadir-core`, \
                 which its row doesn't allow",
            ]
        );
    }

    #[test]
    fn rejects_a_forbidden_edge_to_a_library() {
        use DependencyKind::Normal;
        assert_eq!(
            problems(&[("bench", Normal, &[])], &[("os", Normal, &[])]),
            [
                "docs/01-architecture.md:9: `storage` depends on `bench`, which its row \
                 doesn't allow",
                "docs/01-architecture.md:10: `app` depends on `os`, which its row doesn't allow",
            ]
        );
    }

    #[test]
    fn rejects_any_dependency_on_a_tool() {
        use DependencyKind::Dev;
        let mut metadata = workspace_with(NONE, NONE);
        metadata.packages[2].dependencies.push(Dependency {
            name: "xtask".to_owned(),
            kind: Dev,
            features: Vec::new(),
        });
        let problems: Vec<String> = check(&matrix(ROWS), &metadata)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            problems,
            [
                "docs/01-architecture.md:9: `storage` has a dev dependency on `xtask`, but no \
              package may depend on `xtask`, `hardshell-bench`, or a binary"
            ]
        );
    }

    /// The problems when `app` has `dependency`, in a workspace where `os` is named
    /// `hardshell-os`.
    fn with_hardshell_os(dependency: (&str, DependencyKind, &[&str])) -> Vec<String> {
        let rows = ROWS.replace("`os`", "`hardshell-os`");
        let mut metadata = workspace_with(NONE, NONE);
        metadata.packages[1].name = "hardshell-os".to_owned();
        let (name, kind, features) = dependency;
        metadata.packages[3].dependencies = vec![Dependency {
            name: name.to_owned(),
            kind,
            features: features.iter().map(|&feature| feature.to_owned()).collect(),
        }];
        check(&matrix(&rows), &metadata)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn allows_the_testing_fakes_as_a_dev_dependency() {
        assert_eq!(
            with_hardshell_os(("hardshell-os", DependencyKind::Dev, &["testing"])),
            Vec::<String>::new()
        );
    }

    #[test]
    fn rejects_hardshell_os_in_tests_without_the_testing_feature() {
        assert_eq!(
            with_hardshell_os(("hardshell-os", DependencyKind::Dev, &[])),
            [
                "docs/01-architecture.md:10: `app` has a dev dependency on `hardshell-os`, which \
              its row doesn't allow; tests may also use `hardshell-os` with its `testing` \
              feature"
            ]
        );
    }

    #[test]
    fn rejects_the_testing_fakes_outside_tests() {
        assert_eq!(
            with_hardshell_os(("hardshell-os", DependencyKind::Normal, &["testing"])),
            [
                "docs/01-architecture.md:10: `app` depends on `hardshell-os`, which its row \
              doesn't allow"
            ]
        );
    }

    #[test]
    fn the_testing_exception_is_for_hardshell_os_only() {
        use DependencyKind::Dev;
        assert_eq!(
            problems(NONE, &[("os", Dev, &["testing"])]),
            [
                "docs/01-architecture.md:10: `app` has a dev dependency on `os`, which its row \
              doesn't allow; tests may also use `hardshell-os` with its `testing` feature"
            ]
        );
    }

    #[test]
    fn rejects_a_row_that_names_a_higher_layer() {
        use DependencyKind::Normal;
        let rows = ROWS.replace(
            "| `os` | `crates/os` | 1 | `core` |",
            "| `os` | `crates/os` | 1 | `core`, `storage` |",
        );
        let mut metadata = workspace_with(NONE, NONE);
        metadata.packages[1].dependencies.push(Dependency {
            name: "storage".to_owned(),
            kind: Normal,
            features: Vec::new(),
        });
        let problems: Vec<String> = check(&matrix(&rows), &metadata)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            problems,
            [
                "docs/01-architecture.md:8: `os` (layer 1) depends on `storage` (layer 2), which \
              isn't in a lower layer"
            ]
        );
    }

    #[test]
    fn rejects_a_dependency_on_the_same_layer() {
        use DependencyKind::Normal;
        let rows = ROWS
            .replace(
                "| `storage` | `crates/storage` | 2 |",
                "| `storage` | `crates/storage` | 1 |",
            )
            .replace(
                "| `os` | `crates/os` | 1 | `core` |",
                "| `os` | `crates/os` | 1 | `core`, `storage` |",
            );
        let mut metadata = workspace_with(NONE, NONE);
        metadata.packages[1].dependencies.push(Dependency {
            name: "storage".to_owned(),
            kind: Normal,
            features: Vec::new(),
        });
        let problems: Vec<String> = check(&matrix(&rows), &metadata)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            problems,
            [
                "docs/01-architecture.md:8: `os` (layer 1) depends on `storage` (layer 1), which \
              isn't in a lower layer"
            ]
        );
    }

    #[test]
    fn tool_rows_follow_their_cells() {
        use DependencyKind::Normal;
        let mut metadata = workspace_with(NONE, NONE);
        // `bench` allows layers 0–2 only; `xtask` allows every row above it, but `app` is a
        // binary, so only the binary rule rejects that one.
        metadata.packages[5].dependencies.push(Dependency {
            name: "app".to_owned(),
            kind: Normal,
            features: Vec::new(),
        });
        let rows = ROWS.replace("any package in layers 0–2", "any package in layers 0-1");
        let problems: Vec<String> = check(&matrix(&rows), &metadata)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            problems,
            [
                "docs/01-architecture.md:12: `bench` depends on `storage`, which its row \
                 doesn't allow",
                "docs/01-architecture.md:12: `bench` depends on `app`, but no package may \
                 depend on `xtask`, `hardshell-bench`, or a binary",
            ]
        );
    }

    #[test]
    fn rejects_packages_on_one_side_only_and_wrong_paths() {
        let rows = ROWS
            .replace("| `app` | `apps/app` |", "| `app` | `apps/other` |")
            .replace(
                "| `bench` | `bench` | tool | any package in layers 0–2 |",
                "| `ghost` | `ghost` | 1 | `core` |",
            );
        let problems: Vec<String> = check(&matrix(&rows), &workspace_with(NONE, NONE))
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            problems,
            [
                "docs/01-architecture.md:10: `app` is in `apps/app`, not in `apps/other` as the \
                 table says",
                "docs/01-architecture.md:12: `ghost` is in the table but not in the workspace",
                "docs/01-architecture.md:3: `bench` (`bench`) is in the workspace but not in the \
                 table",
            ]
        );
    }

    fn parse_problems(text: &str) -> Vec<String> {
        Matrix::parse(text)
            .unwrap_err()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn rejects_a_document_without_the_heading_or_table() {
        assert_eq!(
            parse_problems("# Architecture\n"),
            ["docs/01-architecture.md: no `### Dependency matrix` heading"]
        );
        assert_eq!(
            parse_problems("### Dependency matrix\n\nText.\n\n## Next\n| a |\n"),
            ["docs/01-architecture.md:1: no table under the heading"]
        );
        assert_eq!(
            parse_problems("### Dependency matrix\n| Package | Path | Layer |\n"),
            ["docs/01-architecture.md:2: the table's columns must be \
              `Package | Path | Layer | May depend on`"]
        );
        assert_eq!(
            parse_problems(
                "### Dependency matrix\n| Package | Path | Layer | May depend on |\n| `a` | `a` | 0 | `b` |\n"
            ),
            ["docs/01-architecture.md:3: expected the table's separator line after its header"]
        );
    }

    #[test]
    fn rejects_rows_it_cannot_read() {
        let rows = "\
| `core` | `crates/core` | 0 |
| core | `crates/core` | 0 | `b` |
| `core` | crates/core | 0 | `b` |
| `core` | `crates/core` | low | `b` |
| `core` | `crates/core` | 0 | b, `c` |
| `core` | `crates/core` | 0 | any package in layers 3–1 |
| `core` | `crates/core` | 0 | `b` |
| `core` | `crates/core` | 0 | `b` |
| `core` | `crates/core` | 0 | `b`";
        assert_eq!(
            parse_problems(&format!("{HEADER}{rows}\n")),
            [
                "docs/01-architecture.md:7: expected 4 cells, found 3",
                "docs/01-architecture.md:8: the package `core` isn't in backticks",
                "docs/01-architecture.md:9: the path `crates/core` isn't in backticks",
                "docs/01-architecture.md:10: the layer `low` isn't a number or `tool`",
                "docs/01-architecture.md:11: can't read `b, `c``: expected package names in \
                 backticks, `any package above`, or `any package in layers A–B`",
                "docs/01-architecture.md:12: can't read `any package in layers 3–1`: expected \
                 package names in backticks, `any package above`, or `any package in layers A–B`",
                "docs/01-architecture.md:14: `core` has a second row",
                "docs/01-architecture.md:15: a table row must start and end with `|`",
            ]
        );
    }

    #[test]
    fn reads_the_real_matrix() {
        let text = std::fs::read_to_string(workspace::root().join(super::ARCHITECTURE)).unwrap();
        let matrix = Matrix::parse(&text).unwrap();
        assert_eq!(matrix.rows.len(), 15);
        let xtask = matrix.row("xtask").unwrap();
        assert_eq!(
            (xtask.layer, &xtask.allowed),
            (Layer::Tool, &Allowed::Above)
        );
        let bench = matrix.row("hardshell-bench").unwrap();
        assert_eq!(
            (bench.layer, &bench.allowed),
            (Layer::Tool, &Allowed::Layers(0, 7))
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
    fn fails_a_fixture_with_a_forbidden_edge_and_a_binary() {
        let dir = fixture::workspace(
            "layers",
            &[
                Member {
                    dir: "core",
                    name: "core",
                    tables: "",
                    root: ("src/lib.rs", GOOD_LIB),
                },
                Member {
                    dir: "storage",
                    name: "storage",
                    tables: "[dependencies]\ncore = { path = \"../core\" }\n",
                    root: ("src/lib.rs", GOOD_LIB),
                },
                Member {
                    dir: "app",
                    name: "app",
                    tables: "[dependencies]\nstorage = { path = \"../storage\" }\n",
                    root: ("src/main.rs", GOOD_MAIN),
                },
                Member {
                    dir: "lower",
                    name: "lower",
                    tables: "[dependencies]\nstorage = { path = \"../storage\" }\n\
                             app = { path = \"../app\" }\n",
                    root: ("src/lib.rs", GOOD_LIB),
                },
            ],
        );
        dir.write(
            "docs/01-architecture.md",
            &format!(
                "{HEADER}\
                 | `core` | `core` | 0 | |\n\
                 | `lower` | `lower` | 1 | `core` |\n\
                 | `storage` | `storage` | 2 | `core` |\n\
                 | `app` | `app` | 3 | `storage` |\n"
            ),
        );
        let problems: Vec<String> = run(dir.path()).iter().map(ToString::to_string).collect();
        // Cargo ignores a dependency on a package without a library, with a warning, but
        // `cargo metadata` still lists it.
        assert_eq!(
            problems,
            [
                "docs/01-architecture.md:8: `lower` depends on `app`, but no package may depend \
                 on `xtask`, `hardshell-bench`, or a binary",
                "docs/01-architecture.md:8: `lower` depends on `storage`, which its row doesn't \
                 allow",
            ]
        );
    }
}
