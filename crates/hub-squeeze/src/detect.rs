//! Decide which shape-aware filter fits a tool result: first from the command
//! text (or tool name), then by sniffing the content.

use once_cell::sync::Lazy;
use regex::Regex;

/// The output shape of a tool result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    GitDiff,
    GitStatus,
    GitLog,
    Test,
    Build,
    Listing,
    Grep,
    Generic,
}

impl Kind {
    /// Filter name reported in `SqueezeStats::filters`.
    pub fn filter_name(self) -> &'static str {
        match self {
            Kind::GitDiff => "git-diff",
            Kind::GitStatus => "git-status",
            Kind::GitLog => "git-log",
            Kind::Test => "test-output",
            Kind::Build => "build-log",
            Kind::Listing => "listing",
            Kind::Grep => "grep",
            Kind::Generic => "generic",
        }
    }
}

fn re(p: &str) -> Regex {
    Regex::new(p).expect("static regex")
}

static CMD_TEST: Lazy<Regex> = Lazy::new(|| {
    re(r"(?x)
        \bcargo\s+(?:\+\S+\s+)?(?:test|nextest)\b
      | \bpy\.?test\b
      | \bpython\d?(?:\.\d+)?\s+-m\s+(?:pytest|unittest)\b
      | \b(?:jest|vitest|mocha|ava|tap)\b
      | \bgo\s+test\b
      | \b(?:npm|pnpm|yarn|bun)\s+(?:run\s+)?test\b
      | \bmake\s+(?:check|test)\b
      | \bdeno\s+test\b
      | \bmix\s+test\b
      | \brspec\b
      | \bphpunit\b
      | \bdotnet\s+test\b
      | \bctest\b
    ")
});
static CMD_DIFF: Lazy<Regex> = Lazy::new(|| {
    re(r"(?x)
        \bgit\b[^|;&]*?\b(?:diff|show)\b
      | \bgit\b[^|;&]*?\blog\b[^|;&]*?\s(?:-p|--patch|-u)\b
      | ^\s*diff\s+-\w*u
    ")
});
static CMD_STATUS: Lazy<Regex> = Lazy::new(|| re(r"\bgit\b[^|;&]*?\bstatus\b"));
static CMD_LOG: Lazy<Regex> = Lazy::new(|| re(r"\bgit\b[^|;&]*?\b(?:log|reflog|whatchanged)\b"));
static CMD_BUILD: Lazy<Regex> = Lazy::new(|| {
    re(r"(?x)
        \bcargo\s+(?:\+\S+\s+)?(?:build|b|check|c|clippy|install|run|r|doc|update|fetch|bench)\b
      | \b(?:npm|pnpm|yarn|bun)\s+(?:install|i|ci|add|update|upgrade|run\s+build|build)\b
      | ^\s*(?:yarn|pnpm\s+i|npm\s+i)\s*$
      | \btsc\b | \bmake\b | \bcmake\b | \bninja\b | \bmeson\b
      | \b(?:gradle|gradlew|mvn|sbt|bazel)\b
      | \bpip3?\s+install\b | \buv\s+(?:sync|pip|add|lock)\b | \bpoetry\s+(?:install|add|lock)\b
      | \bgo\s+(?:build|mod|get|install|vet)\b
      | \bdocker\s+(?:build|compose\s+build|buildx)\b
      | \b(?:next|vite|nuxt|astro)\s+build\b | \bwebpack\b | \besbuild\b
      | \bdotnet\s+(?:build|restore)\b | \bswift\s+build\b
    ")
});
static CMD_GREP: Lazy<Regex> = Lazy::new(|| {
    re(r"\b(?:rg|ripgrep|grep|egrep|fgrep|ag|ack|search_files|codebase_search|grep_search)\b")
});
static CMD_LISTING: Lazy<Regex> = Lazy::new(|| {
    re(
        r"\b(?:ls|tree|find|fd|fdfind|dir|glob|list_dir|list_files|list_directory|file_search|exa|eza)\b",
    )
});

/// Pick a filter from the command text or tool name (case-insensitive).
pub fn kind_from_hint(hint: &str) -> Option<Kind> {
    let h = hint.to_lowercase();
    let table: [(&Lazy<Regex>, Kind); 7] = [
        (&CMD_TEST, Kind::Test),
        (&CMD_DIFF, Kind::GitDiff),
        (&CMD_STATUS, Kind::GitStatus),
        (&CMD_LOG, Kind::GitLog),
        (&CMD_BUILD, Kind::Build),
        (&CMD_GREP, Kind::Grep),
        (&CMD_LISTING, Kind::Listing),
    ];
    table.iter().find(|(r, _)| r.is_match(&h)).map(|(_, k)| *k)
}

static SNIFF_LOG_COMMIT: Lazy<Regex> = Lazy::new(|| re(r"^commit [0-9a-f]{7,64}\b"));
static SNIFF_GREP: Lazy<Regex> = Lazy::new(|| re(r"^[^:\s][^:]*:\d+[:-]"));
static SNIFF_TEST: Lazy<Regex> = Lazy::new(|| {
    re(r"(?x)
        ^test\ result:\ |^running\ \d+\ tests?$|^test\ \S+\ \.\.\.\ (?:ok|FAILED|ignored)
      | ^=+\ .*(?:test\ session\ starts|passed|failed|error).*=+$
      | ^\S+::\S+.*\s(?:PASSED|FAILED|ERROR)
      | ^Tests:\s+\d+ | ^Test\ Suites:
      | ^\s*---\ (?:PASS|FAIL):\ | ^(?:ok|FAIL)\s+\S+\s+[\d.]+s$
      | ^\s*(?:PASS|FAIL)\s+\S+\.(?:test|spec)\.
    ")
});
static SNIFF_BUILD: Lazy<Regex> = Lazy::new(|| {
    re(r"(?x)
        ^\s*(?:Compiling|Downloaded|Downloading|Checking)\s+\S+\s+v?\d
      | ^npm\ (?:WARN|warn|notice|http|timing)\b | ^added\ \d+\ packages
      | ^Progress:\ resolved\ \d+ | ^(?:Collecting|Requirement\ already\ satisfied)\b
      | ^make(?:\[\d+\])?:\ | ^\[\s*\d+%\]\ (?:Building|Linking)
    ")
});
static SNIFF_TREE: Lazy<Regex> = Lazy::new(|| re(r"(?:├──|└──|\|--|`--) "));

/// Guess the output shape from the content alone.
pub fn sniff(text: &str) -> Kind {
    let mut diff_git = 0usize;
    let mut minus_hdr = false;
    let mut plus_hdr = false;
    let mut hunk = 0usize;
    let mut commits = 0usize;
    let mut status_hdr = 0usize;
    let mut tests = 0usize;
    let mut build = 0usize;
    let mut grep = 0usize;
    let mut tree = 0usize;
    let mut pathlike = 0usize;
    let mut nonblank = 0usize;

    for line in text.lines().take(4000) {
        if line.trim().is_empty() {
            continue;
        }
        nonblank += 1;
        if line.starts_with("diff --git ") {
            diff_git += 1;
        } else if line.starts_with("--- ") {
            minus_hdr = true;
        } else if line.starts_with("+++ ") {
            plus_hdr = true;
        } else if line.starts_with("@@ -") {
            hunk += 1;
        }
        if SNIFF_LOG_COMMIT.is_match(line) {
            commits += 1;
        }
        if matches!(
            line,
            "Changes to be committed:"
                | "Changes not staged for commit:"
                | "Untracked files:"
                | "Unmerged paths:"
        ) || line.starts_with("nothing to commit")
        {
            status_hdr += 1;
        }
        if SNIFF_TEST.is_match(line) {
            tests += 1;
        }
        if SNIFF_BUILD.is_match(line) {
            build += 1;
        }
        if SNIFF_GREP.is_match(line) {
            grep += 1;
        }
        if SNIFF_TREE.is_match(line) {
            tree += 1;
        }
        if !line.contains(' ') && (line.contains('/') || line.contains('.')) {
            pathlike += 1;
        }
    }

    if diff_git > 0 || (minus_hdr && plus_hdr && hunk > 0) {
        return Kind::GitDiff;
    }
    if commits > 0 {
        return Kind::GitLog;
    }
    if status_hdr > 0 {
        return Kind::GitStatus;
    }
    if tests >= 2 {
        return Kind::Test;
    }
    if build >= 3 {
        return Kind::Build;
    }
    if nonblank >= 10 && grep * 10 >= nonblank * 6 {
        return Kind::Grep;
    }
    if tree >= 3 || (nonblank >= 20 && pathlike * 10 >= nonblank * 8) {
        return Kind::Listing;
    }
    Kind::Generic
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints() {
        assert_eq!(
            kind_from_hint("cargo test -p foo 2>&1 | tail -80"),
            Some(Kind::Test)
        );
        assert_eq!(
            kind_from_hint("cd x && cargo build --release"),
            Some(Kind::Build)
        );
        assert_eq!(
            kind_from_hint("git -C repo diff HEAD~1"),
            Some(Kind::GitDiff)
        );
        assert_eq!(kind_from_hint("git log -p -3"), Some(Kind::GitDiff));
        assert_eq!(kind_from_hint("git log --oneline -20"), Some(Kind::GitLog));
        assert_eq!(kind_from_hint("git status"), Some(Kind::GitStatus));
        assert_eq!(kind_from_hint("rg -n foo src"), Some(Kind::Grep));
        assert_eq!(kind_from_hint("ls -la"), Some(Kind::Listing));
        assert_eq!(kind_from_hint("Grep"), Some(Kind::Grep));
        assert_eq!(kind_from_hint("Glob"), Some(Kind::Listing));
        assert_eq!(kind_from_hint("npm install"), Some(Kind::Build));
        assert_eq!(kind_from_hint("pytest -x tests/"), Some(Kind::Test));
        assert_eq!(kind_from_hint("echo hi"), None);
    }

    #[test]
    fn sniffing() {
        assert_eq!(
            sniff("diff --git a/x b/x\n@@ -1 +1 @@\n-a\n+b\n"),
            Kind::GitDiff
        );
        assert_eq!(
            sniff("commit 0123456789abcdef\nAuthor: A <a@b>\n"),
            Kind::GitLog
        );
        assert_eq!(
            sniff("On branch main\nUntracked files:\n\tx\n"),
            Kind::GitStatus
        );
        assert_eq!(
            sniff("running 2 tests\ntest a ... ok\ntest result: ok. 2 passed"),
            Kind::Test
        );
        assert_eq!(sniff("hello world"), Kind::Generic);
    }
}
