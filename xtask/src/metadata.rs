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

//! The parts of `cargo metadata`'s output that the checks read: the packages, which of them are
//! workspace members, each package's declared dependencies, and its build targets.
//!
//! `cargo metadata` without `--filter-platform` lists the dependencies of every target, not
//! only the host's, and with `--all-features` it includes every optional dependency, so a
//! check that reads it sees everything any build could use.

use std::path::{Path, PathBuf};

use crate::json::{self, Json};
use crate::problem::Problem;
use crate::{cargo, workspace};

/// The workspace as `cargo metadata` describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Metadata {
    /// The workspace root.
    pub(crate) root: PathBuf,
    /// Every package in the dependency graph, members and dependencies alike.
    pub(crate) packages: Vec<Package>,
    /// The package IDs of the workspace's members.
    pub(crate) members: Vec<String>,
}

/// One package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Package {
    /// Cargo's unique ID for the package, which names its source and version.
    pub(crate) id: String,
    /// The package's name, such as `hardshell-core`.
    pub(crate) name: String,
    /// Its version, such as `0.4.0`.
    pub(crate) version: String,
    /// Where it comes from, such as `registry+https://github.com/rust-lang/crates.io-index`;
    /// `None` for a package from a local path, which every workspace member is.
    pub(crate) source: Option<String>,
    /// The path of its `Cargo.toml`.
    pub(crate) manifest_path: PathBuf,
    /// The dependencies its manifest declares.
    pub(crate) dependencies: Vec<Dependency>,
    /// Its build targets: its library, binaries, tests, benchmarks, examples, and build script.
    pub(crate) targets: Vec<Target>,
}

impl Package {
    /// The folder that holds the package's `Cargo.toml`.
    pub(crate) fn dir(&self) -> &Path {
        self.manifest_path.parent().unwrap_or(&self.manifest_path)
    }

    /// Whether another package can depend on this one, which takes a library target.
    pub(crate) fn has_library(&self) -> bool {
        self.targets.iter().any(Target::is_library)
    }
}

/// A dependency as a manifest declares it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Dependency {
    /// The name of the package depended on, even when the manifest renames it.
    pub(crate) name: String,
    /// The table it is declared in.
    pub(crate) kind: DependencyKind,
    /// The features the declaration turns on.
    pub(crate) features: Vec<String>,
}

/// Which table of a manifest declares a dependency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DependencyKind {
    /// `[dependencies]`: used by the package's code.
    Normal,
    /// `[dev-dependencies]`: used only by its tests, benchmarks, and examples.
    Dev,
    /// `[build-dependencies]`: used by its build script.
    Build,
}

/// One build target of a package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    /// The target's kinds, such as `lib`, `bin`, `test`, or `custom-build` for a build script.
    pub(crate) kinds: Vec<String>,
    /// The path of the target's crate root: the file the compiler starts from.
    pub(crate) src_path: PathBuf,
}

impl Target {
    /// Whether the target is a library that other packages can depend on.
    pub(crate) fn is_library(&self) -> bool {
        self.kinds
            .iter()
            .any(|kind| matches!(kind.as_str(), "lib" | "rlib" | "dylib" | "proc-macro"))
    }
}

impl Metadata {
    /// Runs `cargo metadata` in `root` and reads its output.
    ///
    /// # Errors
    ///
    /// A problem when the command fails or its output can't be read.
    pub(crate) fn load(root: &Path) -> Result<Metadata, Problem> {
        let text = cargo::output(root, cargo::METADATA)?;
        Metadata::parse(&text).map_err(|reason| {
            Problem::new(format!(
                "can't read the output of {}: {reason}",
                cargo::describe(cargo::METADATA)
            ))
        })
    }

    /// Reads the text that `cargo metadata --format-version 1` prints.
    ///
    /// # Errors
    ///
    /// The reason when the text isn't JSON, or lacks a field the checks need.
    pub(crate) fn parse(text: &str) -> Result<Metadata, String> {
        let value = json::parse(text).map_err(|error| format!("invalid JSON: {error}"))?;
        let version = value.get("version").and_then(|version| match version {
            Json::Number(number) => Some(number.as_str()),
            Json::Null | Json::Bool(_) | Json::String(_) | Json::Array(_) | Json::Object(_) => None,
        });
        if version != Some("1") {
            return Err("its `version` isn't 1".to_owned());
        }
        let root = PathBuf::from(string(&value, "workspace_root", "the output")?);
        let members = array(&value, "workspace_members", "the output")?
            .iter()
            .map(|member| {
                member
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| "a workspace member isn't a string".to_owned())
            })
            .collect::<Result<_, _>>()?;
        let packages = array(&value, "packages", "the output")?
            .iter()
            .map(package)
            .collect::<Result<_, _>>()?;
        Ok(Metadata {
            root,
            packages,
            members,
        })
    }

    /// Whether `package` is a member of the workspace.
    pub(crate) fn is_member(&self, package: &Package) -> bool {
        self.members.contains(&package.id)
    }

    /// The workspace's members, in the order `cargo metadata` lists the packages.
    pub(crate) fn members(&self) -> impl Iterator<Item = &Package> {
        self.packages
            .iter()
            .filter(|package| self.is_member(package))
    }

    /// The workspace member named `name`.
    pub(crate) fn member(&self, name: &str) -> Option<&Package> {
        self.members().find(|package| package.name == name)
    }

    /// Names `path` as problem lines do, relative to the workspace root.
    pub(crate) fn display(&self, path: &Path) -> String {
        workspace::display(&self.root, path)
    }

    /// Reads a file that `cargo metadata` names, such as a manifest or a crate root, as UTF-8
    /// text.
    ///
    /// # Errors
    ///
    /// A problem naming the file as [`Metadata::display`] does, when it can't be read or isn't
    /// UTF-8.
    pub(crate) fn read(&self, path: &Path) -> Result<String, Problem> {
        workspace::read(&self.root, path)
    }
}

fn field<'a>(value: &'a Json, key: &str, owner: &str) -> Result<&'a Json, String> {
    value
        .get(key)
        .ok_or_else(|| format!("{owner} has no `{key}`"))
}

fn string<'a>(value: &'a Json, key: &str, owner: &str) -> Result<&'a str, String> {
    field(value, key, owner)?
        .as_str()
        .ok_or_else(|| format!("the `{key}` of {owner} isn't a string"))
}

fn array<'a>(value: &'a Json, key: &str, owner: &str) -> Result<&'a [Json], String> {
    field(value, key, owner)?
        .as_array()
        .ok_or_else(|| format!("the `{key}` of {owner} isn't an array"))
}

fn strings(value: &Json, key: &str, owner: &str) -> Result<Vec<String>, String> {
    array(value, key, owner)?
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("an item of the `{key}` of {owner} isn't a string"))
        })
        .collect()
}

fn package(value: &Json) -> Result<Package, String> {
    let id = string(value, "id", "a package")?.to_owned();
    let owner = format!("package `{id}`");
    let source = match field(value, "source", &owner)? {
        Json::Null => None,
        Json::String(source) => Some(source.clone()),
        Json::Bool(_) | Json::Number(_) | Json::Array(_) | Json::Object(_) => {
            return Err(format!("the `source` of {owner} isn't a string or null"));
        }
    };
    let dependencies = array(value, "dependencies", &owner)?
        .iter()
        .map(|dependency| self::dependency(dependency, &owner))
        .collect::<Result<_, _>>()?;
    let targets = array(value, "targets", &owner)?
        .iter()
        .map(|target| {
            Ok(Target {
                kinds: strings(target, "kind", &format!("a target of {owner}"))?,
                src_path: PathBuf::from(string(
                    target,
                    "src_path",
                    &format!("a target of {owner}"),
                )?),
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(Package {
        name: string(value, "name", &owner)?.to_owned(),
        version: string(value, "version", &owner)?.to_owned(),
        manifest_path: PathBuf::from(string(value, "manifest_path", &owner)?),
        source,
        dependencies,
        targets,
        id,
    })
}

fn dependency(value: &Json, package: &str) -> Result<Dependency, String> {
    let owner = format!("a dependency of {package}");
    let kind = match field(value, "kind", &owner)? {
        Json::Null => DependencyKind::Normal,
        Json::String(kind) if kind == "dev" => DependencyKind::Dev,
        Json::String(kind) if kind == "build" => DependencyKind::Build,
        Json::String(_) | Json::Bool(_) | Json::Number(_) | Json::Array(_) | Json::Object(_) => {
            return Err(format!(
                "the `kind` of {owner} isn't null, \"dev\", or \"build\""
            ));
        }
    };
    Ok(Dependency {
        name: string(value, "name", &owner)?.to_owned(),
        kind,
        features: strings(value, "features", &owner)?,
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Dependency, DependencyKind, Metadata};
    use crate::workspace;

    const SAMPLE: &str = r#"{
        "version": 1,
        "workspace_root": "/repo",
        "workspace_members": ["path+file:///repo/a#a@0.1.0"],
        "packages": [
            {
                "id": "path+file:///repo/a#a@0.1.0",
                "name": "a",
                "version": "0.1.0",
                "source": null,
                "manifest_path": "/repo/a/Cargo.toml",
                "dependencies": [
                    {"name": "b", "kind": null, "features": [], "req": "^0.4"},
                    {"name": "c", "kind": "dev", "features": ["testing"]},
                    {"name": "d", "kind": "build", "features": []}
                ],
                "targets": [
                    {"kind": ["lib"], "src_path": "/repo/a/src/lib.rs"},
                    {"kind": ["test"], "src_path": "/repo/a/tests/t.rs"}
                ]
            },
            {
                "id": "registry+https://github.com/rust-lang/crates.io-index#b@0.4.0",
                "name": "b",
                "version": "0.4.0",
                "source": "registry+https://github.com/rust-lang/crates.io-index",
                "manifest_path": "/home/.cargo/b-0.4.0/Cargo.toml",
                "dependencies": [],
                "targets": [{"kind": ["bin"], "src_path": "/home/.cargo/b-0.4.0/src/main.rs"}]
            }
        ]
    }"#;

    #[test]
    fn reads_packages_members_dependencies_and_targets() {
        let metadata = Metadata::parse(SAMPLE).unwrap();
        assert_eq!(metadata.root, Path::new("/repo"));
        let a = metadata.member("a").unwrap();
        assert_eq!(a.version, "0.1.0");
        assert_eq!(a.source, None);
        assert_eq!(a.dir(), Path::new("/repo/a"));
        assert_eq!(
            a.dependencies,
            [
                Dependency {
                    name: "b".to_owned(),
                    kind: DependencyKind::Normal,
                    features: Vec::new(),
                },
                Dependency {
                    name: "c".to_owned(),
                    kind: DependencyKind::Dev,
                    features: vec!["testing".to_owned()],
                },
                Dependency {
                    name: "d".to_owned(),
                    kind: DependencyKind::Build,
                    features: Vec::new(),
                },
            ]
        );
        assert!(a.has_library());
        let b = &metadata.packages[1];
        assert!(!metadata.is_member(b));
        assert_eq!(metadata.member("b"), None);
        assert_eq!(
            b.source.as_deref(),
            Some("registry+https://github.com/rust-lang/crates.io-index")
        );
        assert!(!b.has_library());
        assert_eq!(metadata.display(&a.targets[1].src_path), "a/tests/t.rs");
    }

    fn reason(text: &str) -> String {
        Metadata::parse(text).unwrap_err()
    }

    #[test]
    fn rejects_text_that_is_not_json() {
        assert_eq!(
            reason("{"),
            "invalid JSON: expected a member name at byte 1"
        );
    }

    #[test]
    fn rejects_another_format_version() {
        assert_eq!(reason(r#"{"version": 2}"#), "its `version` isn't 1");
        assert_eq!(reason(r#"{"version": "1"}"#), "its `version` isn't 1");
    }

    #[test]
    fn rejects_missing_and_mistyped_fields() {
        let cases = [
            (
                SAMPLE.replace(r#""workspace_root": "/repo","#, ""),
                "the output has no `workspace_root`",
            ),
            (
                SAMPLE.replace(r#""workspace_members": ["#, r#""workspace_members": [1, "#),
                "a workspace member isn't a string",
            ),
            (
                SAMPLE.replace(r#""source": null"#, r#""source": 1"#),
                "the `source` of package `path+file:///repo/a#a@0.1.0` isn't a string or null",
            ),
            (
                SAMPLE.replace(r#""kind": "dev""#, r#""kind": "normal""#),
                "the `kind` of a dependency of package `path+file:///repo/a#a@0.1.0` isn't null, \"dev\", or \"build\"",
            ),
            (
                SAMPLE.replace(r#""features": ["testing"]"#, r#""features": "testing""#),
                "the `features` of a dependency of package `path+file:///repo/a#a@0.1.0` isn't an array",
            ),
            (
                SAMPLE.replace(r#"{"kind": ["lib"], "#, r#"{"kind": [7], "#),
                "an item of the `kind` of a target of package `path+file:///repo/a#a@0.1.0` isn't a string",
            ),
            (
                SAMPLE.replace(r#""packages": ["#, r#""packages": [3, "#),
                "a package has no `id`",
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(reason(&text), expected);
        }
    }

    #[test]
    fn loads_the_real_workspace() {
        let root = workspace::root();
        let metadata = Metadata::load(&root).unwrap();
        assert_eq!(metadata.members().count(), 15);
        let core = metadata.member("hardshell-core").unwrap();
        assert_eq!(metadata.display(core.dir()), "crates/core");
    }
}
