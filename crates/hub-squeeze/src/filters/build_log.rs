//! `build-log`: drop progress/fetch noise from compilers and package managers,
//! keep warnings and errors with their context, and dedupe identical
//! diagnostics with `(×N)`.

use std::collections::{HashMap, HashSet};

use once_cell::sync::Lazy;
use regex::Regex;

use crate::util::{is_marker, join_lines, tidy_blank_lines};

/// Cargo-style status lines (`   Compiling serde v1.0.0`).
pub(crate) static CARGO_NOISE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"^\s*(?:Compiling|Checking|Downloaded|Downloading|Fresh|Blocking|Locking|Updating|Adding|Unpacking|Documenting|Packaging|Verifying|Archiving|Dirty)\s+\S",
    )
    .expect("static regex")
});

static NOISE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?x)
        ^npm\ (?:http|timing|sill|silly|verb|verbose|info)\b
      | ^[\u{2800}-\u{28FF}] | ^⸨
      | ^Progress:\ resolved\ \d+
      | ^\++$
      | ^\s*(?:Collecting|Downloading|Using\ cached|Requirement\ already\ satisfied:|Obtaining|Preparing\ metadata|Building\ wheel\ for|Created\ wheel\ for|Stored\ in\ directory:|Getting\ requirements\ to\ build|Installing\ build\ dependencies|Attempting\ uninstall|Found\ existing\ installation|Uninstalling|Successfully\ uninstalled)\b
      | ^\s*━+
      | ^make(?:\[\d+\])?:\ (?:Entering|Leaving)\ directory
      | ^\[\s*\d+%\]\ (?:Building|Scanning|Generating|Automatic)\b
      | ^>\ Task\ \S+(?:\ (?:UP-TO-DATE|NO-SOURCE|FROM-CACHE|SKIPPED))?$
      | ^go:\ (?:downloading|finding|extracting)\ \S+
      | ^\#\d+\ (?:DONE|CACHED|sha256:|extracting\ sha256)
      | ^\s*(?:Downloading|Downloaded)\ \S+\ \(\d
      | ^(?:Resolving|Fetching|Linking):?\ .*\d+/\d+
    ",
    )
    .expect("static regex")
});

static DIAG_HEAD: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?x)
        ^(?:warning|error|note)(?:\[\w+\])?:
      | ^npm\ (?:WARN|warn|ERR!|error)\b
      | ^\S.*?(?:\(\d+,\d+\)|:\d+:\d+):?\s*-?\s*(?:warning|error)\b
      | ^(?:WARN|WARNING|ERROR)\b
    ",
    )
    .expect("static regex")
});

/// Continuation lines of a diagnostic (`10 |     let x = 1;`).
static CONT: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\d+\s").expect("static regex"));

/// Is this line build/fetch progress noise?
pub fn is_build_noise(line: &str) -> bool {
    CARGO_NOISE.is_match(line) || NOISE.is_match(line)
}

/// Drop noise lines; insert one marker counting them.
fn drop_noise(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut dropped = 0usize;
    let mut marker_at: Option<usize> = None;
    for line in text.lines() {
        if !is_marker(line) && is_build_noise(line) {
            dropped += 1;
            if marker_at.is_none() {
                marker_at = Some(out.len());
                out.push(String::new());
            }
            continue;
        }
        out.push(line.to_string());
    }
    if let Some(i) = marker_at {
        out[i] = format!("[squeeze: {dropped} progress lines omitted]");
    }
    out
}

/// Collapse repeated diagnostic blocks (head line + following non-blank
/// lines) to their first occurrence, annotated with `(×N)`.
pub fn dedupe_diagnostics(lines: Vec<String>) -> Vec<String> {
    // Split into blocks: (is_diag, lines).
    let mut blocks: Vec<(bool, Vec<String>)> = Vec::new();
    for l in lines {
        let head = !is_marker(&l) && DIAG_HEAD.is_match(&l);
        let cont =
            !l.trim().is_empty() && (l.starts_with(char::is_whitespace) || CONT.is_match(&l));
        match blocks.last_mut() {
            Some((true, b)) if !head && cont => b.push(l),
            _ => blocks.push((head, vec![l])),
        }
    }
    let mut counts: HashMap<Vec<String>, usize> = HashMap::new();
    for (diag, b) in &blocks {
        if *diag {
            *counts.entry(b.clone()).or_insert(0) += 1;
        }
    }
    if counts.values().all(|&n| n < 2) {
        return blocks.into_iter().flat_map(|(_, b)| b).collect();
    }
    let mut emitted: HashSet<Vec<String>> = HashSet::new();
    let mut out = Vec::new();
    let mut skip_blank = false;
    for (diag, mut b) in blocks {
        if diag {
            let n = counts.get(&b).copied().unwrap_or(1);
            if n > 1 {
                if emitted.contains(&b) {
                    skip_blank = true;
                    continue;
                }
                emitted.insert(b.clone());
                b[0] = format!("{} (×{n})", b[0]);
            }
        } else if skip_blank && b.len() == 1 && b[0].trim().is_empty() {
            skip_blank = false;
            continue;
        }
        skip_blank = false;
        out.extend(b);
    }
    out
}

/// The `build-log` filter.
pub fn build_log(text: &str) -> String {
    let lines = drop_noise(text);
    let lines = dedupe_diagnostics(lines);
    let lines = tidy_blank_lines(lines);
    join_lines(&lines, text.ends_with('\n'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_cargo_noise_keeps_errors() {
        let s = "   Compiling serde v1.0.200
   Compiling hub-ir v0.1.0 (/x/crates/hub-ir)
warning: unused variable: `x`
  --> src/lib.rs:3:9
   |
3  |     let x = 1;
   |         ^ help: if this is intentional, prefix it with an underscore: `_x`

error[E0308]: mismatched types
 --> src/main.rs:2:18
  |
2 |     let n: u32 = \"a\";
  |                  ^^^ expected `u32`, found `&str`

    Finished `dev` profile [unoptimized + debuginfo] target(s) in 3.20s
";
        let out = build_log(s);
        assert!(out.starts_with("[squeeze: 2 progress lines omitted]\nwarning: unused variable"));
        assert!(out.contains("error[E0308]: mismatched types\n --> src/main.rs:2:18"));
        assert!(out.contains("Finished"));
        assert!(!out.contains("Compiling"));
        assert_eq!(build_log(&out), out);
    }

    #[test]
    fn dedupes_identical_warnings() {
        let s = "npm WARN deprecated inflight@1.0.6: leaks memory
npm WARN deprecated glob@7.2.3: unsupported
npm WARN deprecated inflight@1.0.6: leaks memory
npm WARN deprecated inflight@1.0.6: leaks memory
added 10 packages in 2s
";
        let out = build_log(s);
        assert_eq!(
            out,
            "npm WARN deprecated inflight@1.0.6: leaks memory (×3)
npm WARN deprecated glob@7.2.3: unsupported
added 10 packages in 2s
"
        );
        assert_eq!(build_log(&out), out);
    }
}
