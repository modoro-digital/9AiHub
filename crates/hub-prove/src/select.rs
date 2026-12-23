//! Task-selection rules (ADR-016 §2): which commits are worth replaying.
//! Pure functions over paths, numstat and text; no I/O.

use once_cell::sync::Lazy;
use regex::Regex;

use crate::git::Change;

/// Size limits for a candidate (non-ignored paths only).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SizeLimits {
    pub max_files: u32,
    pub max_lines: u32,
}

impl Default for SizeLimits {
    fn default() -> Self {
        Self {
            max_files: 20,
            max_lines: 800,
        }
    }
}

/// What a path is, for selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathKind {
    Test,
    Source,
    /// Docs, config and other files that are counted but are neither.
    Other,
    /// Lockfiles, vendored and generated files: not counted at all.
    Ignored,
}

const SOURCE_EXT: &[&str] = &[
    "rs", "go", "py", "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "java", "kt", "kts",
    "scala", "rb", "php", "c", "h", "cc", "cpp", "cxx", "hpp", "cs", "swift", "m", "mm", "ex",
    "exs", "erl", "hs", "ml", "clj", "dart", "lua", "sh", "bash", "zig", "vue", "svelte", "sql",
];

const LOCKFILES: &[&str] = &[
    "Cargo.lock",
    "package-lock.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lockb",
    "bun.lock",
    "poetry.lock",
    "Pipfile.lock",
    "uv.lock",
    "go.sum",
    "composer.lock",
    "Gemfile.lock",
    "mix.lock",
    "flake.lock",
];

const IGNORED_DIRS: &[&str] = &[
    "vendor",
    "third_party",
    "third-party",
    "node_modules",
    "dist",
    "build",
    "target",
    "out",
    ".next",
    "__snapshots__",
    "generated",
];

const TEST_DIRS: &[&str] = &["tests", "test", "__tests__", "spec", "specs", "testing"];

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn extension(name: &str) -> Option<&str> {
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty()).then_some(ext)
}

/// Classify a repository-relative path.
pub fn classify(path: &str) -> PathKind {
    let name = file_name(path);
    let lower = name.to_ascii_lowercase();
    if LOCKFILES.contains(&name)
        || lower.ends_with(".min.js")
        || lower.ends_with(".min.css")
        || lower.ends_with(".pb.go")
        || lower.ends_with("_pb2.py")
        || lower.contains("_generated.")
        || lower.contains(".generated.")
        || lower.ends_with(".snap")
        || lower.ends_with(".map")
    {
        return PathKind::Ignored;
    }
    let dirs: Vec<&str> = path.split('/').collect();
    let dirs = &dirs[..dirs.len().saturating_sub(1)];
    if dirs.iter().any(|d| IGNORED_DIRS.contains(d)) {
        return PathKind::Ignored;
    }
    let Some(ext) = extension(&lower) else {
        return PathKind::Other;
    };
    if !SOURCE_EXT.contains(&ext) {
        return PathKind::Other;
    }
    let stem = lower.trim_end_matches(&format!(".{ext}")[..]);
    let test_name = stem.starts_with("test_")
        || stem.ends_with("_test")
        || stem.ends_with("_tests")
        || stem == "tests"
        || stem == "test"
        || stem == "conftest"
        || stem.ends_with(".test")
        || stem.ends_with(".spec")
        || stem.ends_with("_spec")
        || stem.ends_with("test") && ext == "java"
        || stem.ends_with("tests") && ext == "cs";
    if test_name || dirs.iter().any(|d| TEST_DIRS.contains(d)) {
        PathKind::Test
    } else {
        PathKind::Source
    }
}

/// Words that make a subject useless as a prompt.
static WEAK_SUBJECT: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)^(wip\b|fixup!|squash!|amend!|revert\b|merge\b|bump\b|release\b|(chore|ci|build|style)(\([^)]*\))?!?:|v?\d+\.\d+(\.\d+)?$|update\s+(deps|dependencies)\b|format(ting)?$|fmt$|typo)",
    )
    .expect("valid regex")
});

/// Whether a commit message describes the change well enough to be a prompt.
pub fn message_ok(message: &str) -> Result<(), &'static str> {
    let subject = message.lines().next().unwrap_or("").trim();
    if subject.chars().count() < 12 || subject.split_whitespace().count() < 3 {
        return Err("message too short to describe the change");
    }
    if WEAK_SUBJECT.is_match(subject) {
        return Err("message is a wip/revert/merge/release/chore/format commit");
    }
    Ok(())
}

static SECRET_PATTERNS: Lazy<Vec<Regex>> = Lazy::new(|| {
    [
        r"AKIA[0-9A-Z]{16}",
        r"ASIA[0-9A-Z]{16}",
        r"gh[pousr]_[A-Za-z0-9]{36,}",
        r"github_pat_[A-Za-z0-9_]{40,}",
        r"xox[abprs]-[A-Za-z0-9-]{10,}",
        r"sk-ant-[A-Za-z0-9_-]{20,}",
        r"sk-(proj-)?[A-Za-z0-9]{32,}",
        r"AIza[0-9A-Za-z_-]{35}",
        r"glpat-[A-Za-z0-9_-]{20,}",
        r"-----BEGIN ([A-Z]+ )?PRIVATE KEY-----",
        r"sk_live_[A-Za-z0-9]{20,}",
    ]
    .iter()
    .map(|p| Regex::new(p).expect("valid regex"))
    .collect()
});

/// Whether any added line of a unified diff looks like a secret.
pub fn has_secret(diff: &str) -> bool {
    diff.lines()
        .filter(|l| l.starts_with('+') && !l.starts_with("+++"))
        .any(|l| SECRET_PATTERNS.iter().any(|re| re.is_match(l)))
}

/// Result of the static (no-execution) checks on one commit.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub test_files: Vec<String>,
    /// Test files the commit deleted (removed before grading).
    pub removed_tests: Vec<String>,
    pub source_files: Vec<String>,
    pub files: u32,
    pub lines: u32,
}

/// Static checks on a commit's changes. `Err` carries the skip reason.
pub fn evaluate(changes: &[Change], limits: SizeLimits) -> Result<Candidate, String> {
    let mut c = Candidate {
        test_files: Vec::new(),
        removed_tests: Vec::new(),
        source_files: Vec::new(),
        files: 0,
        lines: 0,
    };
    for ch in changes {
        let kind = classify(&ch.path);
        if kind == PathKind::Ignored {
            continue;
        }
        let (Some(a), Some(d)) = (ch.added, ch.deleted) else {
            // Images and other binary assets do not matter for grading; binary code does.
            if kind == PathKind::Other {
                continue;
            }
            return Err(format!("binary file {}", ch.path));
        };
        // Docs and other non-code files are part of the commit but not of the
        // size limit: the grade only looks at code.
        if kind != PathKind::Other {
            c.files += 1;
            c.lines += a + d;
        }
        match kind {
            PathKind::Test if ch.removed => c.removed_tests.push(ch.path.clone()),
            PathKind::Test => c.test_files.push(ch.path.clone()),
            PathKind::Source => c.source_files.push(ch.path.clone()),
            _ => {}
        }
    }
    if c.files == 0
        && changes
            .iter()
            .all(|ch| classify(&ch.path) == PathKind::Ignored)
    {
        return Err("only lockfiles, vendored or generated files".into());
    }
    if c.test_files.is_empty() {
        return Err("no test changes".into());
    }
    if c.source_files.is_empty() {
        return Err("tests only, no source changes".into());
    }
    if c.files > limits.max_files {
        return Err(format!("{} files (max {})", c.files, limits.max_files));
    }
    if c.lines > limits.max_lines {
        return Err(format!(
            "{} changed lines (max {})",
            c.lines, limits.max_lines
        ));
    }
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(path: &str, a: u32, d: u32) -> Change {
        Change {
            path: path.into(),
            added: Some(a),
            deleted: Some(d),
            removed: false,
        }
    }

    #[test]
    fn classifies_paths() {
        use PathKind::*;
        for (p, k) in [
            ("src/lib.rs", Source),
            ("crates/a/tests/proxy.rs", Test),
            ("crates/a/src/tests.rs", Test),
            ("pkg/foo_test.go", Test),
            ("app/test_views.py", Test),
            ("web/button.test.tsx", Test),
            ("web/button.spec.ts", Test),
            ("src/__tests__/x.js", Test),
            ("Cargo.lock", Ignored),
            ("vendor/x/y.go", Ignored),
            ("dist/app.min.js", Ignored),
            ("api/x.pb.go", Ignored),
            ("README.md", Other),
            ("Cargo.toml", Other),
            ("src/latest.rs", Source),
            ("src/contest.py", Source),
        ] {
            assert_eq!(classify(p), k, "{p}");
        }
    }

    #[test]
    fn messages() {
        assert!(message_ok("Add retry with backoff to the uploader").is_ok());
        assert!(message_ok("wip").is_err());
        assert!(message_ok("fix").is_err());
        assert!(message_ok("WIP: half of the parser").is_err());
        assert!(message_ok("Revert \"Add the thing that broke\"").is_err());
        assert!(message_ok("Bump serde from 1.0.1 to 1.0.2").is_err());
        assert!(message_ok("v0.2.0").is_err());
        // Conventional-commit maintenance types describe no behaviour change.
        assert!(message_ok("chore: update repo").is_err());
        assert!(message_ok("chore(release): v1.2.3").is_err());
        assert!(message_ok("chore(deps)!: drop node 18 support").is_err());
        assert!(message_ok("ci: run tests on windows too").is_err());
        assert!(message_ok("build: switch the bundler to tsdown").is_err());
        assert!(message_ok("style: apply the new lint rules").is_err());
        assert!(message_ok("fix(parser): keep leading slashes").is_ok());
        assert!(message_ok("Chores scheduler skips weekends now").is_ok());
    }

    #[test]
    fn secrets() {
        assert!(has_secret("+let k = \"AKIAABCDEFGHIJKLMNOP\";"));
        assert!(has_secret("+-----BEGIN RSA PRIVATE KEY-----"));
        assert!(has_secret(
            "+token: ghp_abcdefghijklmnopqrstuvwxyz0123456789AB"
        ));
        assert!(!has_secret("-AKIAABCDEFGHIJKLMNOP removed"));
        assert!(!has_secret("+let k = \"sk-hub-short\";"));
    }

    #[test]
    fn evaluate_rules() {
        let ok = evaluate(
            &[
                ch("src/a.rs", 10, 2),
                ch("tests/a.rs", 20, 0),
                ch("Cargo.lock", 500, 500),
            ],
            SizeLimits::default(),
        )
        .unwrap();
        assert_eq!(ok.files, 2);
        assert_eq!(ok.lines, 32);
        // Docs and images are not counted and do not disqualify.
        let img = Change {
            path: "docs/a.png".into(),
            added: None,
            deleted: None,
            removed: false,
        };
        let ok = evaluate(
            &[
                ch("src/a.rs", 1, 1),
                ch("tests/a.rs", 1, 0),
                ch("README.md", 900, 0),
                img,
            ],
            SizeLimits::default(),
        )
        .unwrap();
        assert_eq!((ok.files, ok.lines), (2, 3));
        assert!(evaluate(&[ch("src/a.rs", 1, 1)], SizeLimits::default())
            .unwrap_err()
            .contains("no test"));
        assert!(evaluate(&[ch("tests/a.rs", 1, 1)], SizeLimits::default())
            .unwrap_err()
            .contains("no source"));
        assert!(evaluate(&[ch("Cargo.lock", 1, 1)], SizeLimits::default())
            .unwrap_err()
            .contains("lockfiles"));
        let big = evaluate(
            &[ch("src/a.rs", 900, 0), ch("tests/a.rs", 1, 0)],
            SizeLimits::default(),
        );
        assert!(big.unwrap_err().contains("changed lines"));
        let bin = Change {
            path: "src/x.rs".into(),
            added: None,
            deleted: None,
            removed: false,
        };
        assert!(
            evaluate(&[bin, ch("tests/a.rs", 1, 0)], SizeLimits::default())
                .unwrap_err()
                .contains("binary")
        );
    }
}
