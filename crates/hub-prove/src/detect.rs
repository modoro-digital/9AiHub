//! Test and prepare command detection per language (ADR-016 §2).

use std::collections::BTreeSet;
use std::path::Path;

use crate::git;

/// Language of the detected toolchain (also picks the default docker image).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Rust,
    Node,
    Python,
    Go,
    Make,
}

impl Lang {
    pub fn default_image(self) -> &'static str {
        match self {
            Lang::Rust => "rust:1-slim",
            Lang::Node => "node:22-slim",
            Lang::Python => "python:3.12-slim",
            Lang::Go => "golang:1-bookworm",
            Lang::Make => "debian:bookworm-slim",
        }
    }
}

/// Detected commands for one commit.
#[derive(Debug, Clone, PartialEq)]
pub struct Commands {
    pub lang: Option<Lang>,
    pub test: String,
    pub prepare: Option<String>,
}

/// Reads a file of the commit's tree.
pub trait TreeReader {
    fn paths(&self) -> &[String];
    fn read(&self, path: &str) -> Option<String>;
}

/// [`TreeReader`] over a commit in a repository.
pub struct GitTree<'a> {
    repo: &'a Path,
    sha: String,
    paths: Vec<String>,
}

impl<'a> GitTree<'a> {
    pub fn new(repo: &'a Path, sha: &str) -> crate::Result<Self> {
        Ok(Self {
            repo,
            sha: sha.to_string(),
            paths: git::ls_tree(repo, sha)?,
        })
    }
}

impl TreeReader for GitTree<'_> {
    fn paths(&self) -> &[String] {
        &self.paths
    }
    fn read(&self, path: &str) -> Option<String> {
        git::show_file(self.repo, &self.sha, path)
            .ok()
            .flatten()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }
}

fn has(tree: &dyn TreeReader, p: &str) -> bool {
    tree.paths().iter().any(|x| x == p)
}

/// `[package] name = "…"` of a Cargo.toml.
fn cargo_package_name(toml_text: &str) -> Option<String> {
    let mut in_package = false;
    for line in toml_text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_package = l == "[package]";
            continue;
        }
        if in_package {
            if let Some(rest) = l.strip_prefix("name") {
                let v = rest.trim_start().strip_prefix('=')?.trim();
                return Some(v.trim_matches('"').trim_matches('\'').to_string());
            }
        }
    }
    None
}

/// Crate names owning `test_files` (nearest Cargo.toml with a `[package]`).
fn cargo_crates(tree: &dyn TreeReader, test_files: &[String]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for f in test_files {
        let mut dir = f.as_str();
        let mut manifest = None;
        while let Some((parent, _)) = dir.rsplit_once('/') {
            dir = parent;
            let m = format!("{dir}/Cargo.toml");
            if has(tree, &m) {
                manifest = Some(m);
                break;
            }
        }
        let manifest = manifest.unwrap_or_else(|| "Cargo.toml".to_string());
        if let Some(name) = tree.read(&manifest).and_then(|t| cargo_package_name(&t)) {
            out.insert(name);
        }
    }
    out
}

fn shell_quote(s: &str) -> String {
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// Detect the test (and prepare) command for a commit tree. `None` = unknown
/// toolchain (use `--test-cmd`).
pub fn detect(tree: &dyn TreeReader, test_files: &[String]) -> Option<Commands> {
    if has(tree, "Cargo.toml") {
        let crates = cargo_crates(tree, test_files);
        let mut test = String::from("cargo test --quiet");
        for c in &crates {
            test.push_str(" -p ");
            test.push_str(&shell_quote(c));
        }
        return Some(Commands {
            lang: Some(Lang::Rust),
            test,
            prepare: Some("cargo fetch --quiet".into()),
        });
    }
    if has(tree, "package.json") {
        let pkg = tree.read("package.json").unwrap_or_default();
        let has_test = serde_json::from_str::<serde_json::Value>(&pkg)
            .ok()
            .and_then(|v| v["scripts"]["test"].as_str().map(str::to_string))
            .is_some_and(|t| !t.contains("no test specified"));
        if has_test {
            let (test, prepare) = if has(tree, "pnpm-lock.yaml") {
                ("pnpm test", "pnpm install --frozen-lockfile")
            } else if has(tree, "yarn.lock") {
                ("yarn test", "yarn install --frozen-lockfile")
            } else if has(tree, "package-lock.json") {
                ("npm test", "npm ci --no-audit --no-fund")
            } else {
                ("npm test", "npm install --no-audit --no-fund")
            };
            return Some(Commands {
                lang: Some(Lang::Node),
                test: test.into(),
                prepare: Some(prepare.into()),
            });
        }
    }
    let python = [
        "pyproject.toml",
        "pytest.ini",
        "setup.cfg",
        "tox.ini",
        "conftest.py",
    ]
    .iter()
    .any(|p| has(tree, p));
    if python {
        return Some(Commands {
            lang: Some(Lang::Python),
            test: "python -m pytest -q".into(),
            prepare: None,
        });
    }
    if has(tree, "go.mod") {
        return Some(Commands {
            lang: Some(Lang::Go),
            test: "go test ./...".into(),
            prepare: Some("go mod download".into()),
        });
    }
    if has(tree, "Makefile")
        && tree
            .read("Makefile")
            .is_some_and(|m| m.lines().any(|l| l.starts_with("test:")))
    {
        return Some(Commands {
            lang: Some(Lang::Make),
            test: "make test".into(),
            prepare: None,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Fake(Vec<String>, HashMap<String, String>);
    impl TreeReader for Fake {
        fn paths(&self) -> &[String] {
            &self.0
        }
        fn read(&self, p: &str) -> Option<String> {
            self.1.get(p).cloned()
        }
    }
    fn fake(files: &[(&str, &str)]) -> Fake {
        Fake(
            files.iter().map(|(p, _)| p.to_string()).collect(),
            files
                .iter()
                .map(|(p, c)| (p.to_string(), c.to_string()))
                .collect(),
        )
    }

    #[test]
    fn rust_workspace_scopes_to_crates() {
        let t = fake(&[
            ("Cargo.toml", "[workspace]\nmembers=[\"crates/a\"]\n"),
            ("crates/a/Cargo.toml", "[package]\nname = \"hub-a\"\n"),
            ("crates/a/tests/x.rs", ""),
            ("crates/b/Cargo.toml", "[package]\nname = \"hub-b\"\n"),
            ("crates/b/src/tests.rs", ""),
        ]);
        let c = detect(
            &t,
            &["crates/a/tests/x.rs".into(), "crates/b/src/tests.rs".into()],
        )
        .unwrap();
        assert_eq!(c.test, "cargo test --quiet -p hub-a -p hub-b");
        assert_eq!(c.lang, Some(Lang::Rust));
    }

    #[test]
    fn single_crate() {
        let t = fake(&[
            ("Cargo.toml", "[package]\nname = \"demo\"\n"),
            ("tests/t.rs", ""),
        ]);
        assert_eq!(
            detect(&t, &["tests/t.rs".into()]).unwrap().test,
            "cargo test --quiet -p demo"
        );
    }

    #[test]
    fn node_python_go_make() {
        let t = fake(&[
            ("package.json", r#"{"scripts":{"test":"vitest run"}}"#),
            ("pnpm-lock.yaml", ""),
        ]);
        let c = detect(&t, &[]).unwrap();
        assert_eq!(c.test, "pnpm test");
        assert_eq!(c.prepare.as_deref(), Some("pnpm install --frozen-lockfile"));
        let t = fake(&[(
            "package.json",
            r#"{"scripts":{"test":"echo \"Error: no test specified\" && exit 1"}}"#,
        )]);
        assert!(detect(&t, &[]).is_none());
        let t = fake(&[("pyproject.toml", "")]);
        assert_eq!(detect(&t, &[]).unwrap().test, "python -m pytest -q");
        let t = fake(&[("go.mod", "module x")]);
        assert_eq!(detect(&t, &[]).unwrap().test, "go test ./...");
        let t = fake(&[("Makefile", "build:\n\ttrue\ntest:\n\t./t.sh\n")]);
        assert_eq!(detect(&t, &[]).unwrap().test, "make test");
        assert!(detect(&fake(&[("README.md", "")]), &[]).is_none());
    }
}
