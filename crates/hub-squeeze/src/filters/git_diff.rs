//! `git-diff`: keep file headers, hunk headers and changed lines; shrink
//! unchanged context to at most one line on each side of a change; when the
//! diff is still larger than the budget, replace whole files beyond the budget
//! with a one-line `+N −M` summary.

use crate::util::{char_len, is_marker, join_lines};

#[derive(Clone, Copy, PartialEq, Eq)]
enum BodyLine {
    Context,
    Change,
    Other,
}

fn classify(line: &str) -> BodyLine {
    if line.is_empty() || line.starts_with(' ') {
        BodyLine::Context
    } else if line.starts_with('+') || line.starts_with('-') {
        BodyLine::Change
    } else {
        BodyLine::Other
    }
}

fn is_hunk_body(line: &str) -> bool {
    line.is_empty()
        || line.starts_with(' ')
        || line.starts_with('+')
        || line.starts_with('-')
        || line.starts_with('\\')
        || line.starts_with('⋯')
}

fn is_file_start(lines: &[&str], i: usize) -> bool {
    let l = lines[i];
    if is_marker(l) {
        return false;
    }
    if l.starts_with("diff --git ") || l.starts_with("diff --cc ") || l.starts_with("diff -") {
        return true;
    }
    // Plain unified diff: "--- a" / "+++ b" / "@@".
    l.starts_with("--- ")
        && lines.get(i + 1).is_some_and(|n| n.starts_with("+++ "))
        && lines.get(i + 2).is_some_and(|n| n.starts_with("@@"))
}

/// Shrink one hunk body (lines after an `@@` header).
fn shrink_hunk(body: &[&str], out: &mut Vec<String>) {
    let kinds: Vec<BodyLine> = body.iter().map(|l| classify(l)).collect();
    let mut i = 0;
    while i < body.len() {
        if kinds[i] != BodyLine::Context {
            out.push(body[i].to_string());
            i += 1;
            continue;
        }
        let start = i;
        while i < body.len() && kinds[i] == BodyLine::Context {
            i += 1;
        }
        let end = i; // exclusive
        let has_prev = start > 0;
        let has_next = end < body.len();
        let len = end - start;
        match (has_prev, has_next) {
            (true, true) => {
                if len <= 3 {
                    out.extend(body[start..end].iter().map(|s| s.to_string()));
                } else {
                    out.push(body[start].to_string());
                    out.push(format!("⋯ {} unchanged lines", len - 2));
                    out.push(body[end - 1].to_string());
                }
            }
            (true, false) => out.push(body[start].to_string()),
            (false, true) => out.push(body[end - 1].to_string()),
            (false, false) => out.push(body[start].to_string()),
        }
    }
}

/// Context shrinking without any budget.
pub fn shrink_context(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut i = 0;
    let mut in_file_header = false;
    while i < lines.len() {
        let line = lines[i];
        if is_marker(line) && !line.starts_with('⋯') {
            out.push(line.to_string());
            i += 1;
            continue;
        }
        if is_file_start(&lines, i) {
            in_file_header = true;
            out.push(line.to_string());
            i += 1;
            continue;
        }
        if line.starts_with("@@") {
            in_file_header = false;
            out.push(line.to_string());
            i += 1;
            let start = i;
            while i < lines.len()
                && is_hunk_body(lines[i])
                && !is_file_start(&lines, i)
                && !lines[i].starts_with("@@")
            {
                i += 1;
            }
            shrink_hunk(&lines[start..i], &mut out);
            continue;
        }
        if in_file_header && line.starts_with("index ") {
            // Blob hashes are pure noise for the model.
            i += 1;
            continue;
        }
        out.push(line.to_string());
        i += 1;
    }
    join_lines(&out, text.ends_with('\n'))
}

struct FileSeg {
    lines: Vec<String>,
    chars: usize,
    added: usize,
    removed: usize,
    hunks: usize,
}

/// Summarize files beyond `budget` chars as `+N −M`.
fn summarize_beyond_budget(text: &str, budget: usize) -> String {
    let mut preamble: Vec<String> = Vec::new();
    let mut files: Vec<FileSeg> = Vec::new();
    let mut in_hunk = false;
    for line in text.lines() {
        // A previous summary line starts its own (always kept) segment.
        let starts = line.starts_with("diff --git ") || line.starts_with("diff --cc ");
        if starts {
            files.push(FileSeg {
                lines: Vec::new(),
                chars: 0,
                added: 0,
                removed: 0,
                hunks: 0,
            });
            in_hunk = false;
        }
        match files.last_mut() {
            None => preamble.push(line.to_string()),
            Some(f) => {
                if line.starts_with("@@") {
                    f.hunks += 1;
                    in_hunk = true;
                } else if in_hunk && line.starts_with('+') {
                    f.added += 1;
                } else if in_hunk && line.starts_with('-') {
                    f.removed += 1;
                } else if !is_hunk_body(line) {
                    in_hunk = false;
                }
                f.chars += char_len(line) + 1;
                f.lines.push(line.to_string());
            }
        }
    }
    if files.is_empty() {
        return text.to_string();
    }
    let mut used: usize = preamble.iter().map(|l| char_len(l) + 1).sum();
    let mut out = preamble;
    for f in files {
        if f.hunks == 0 || used + f.chars <= budget {
            used += f.chars;
            out.extend(f.lines);
        } else {
            let head = f.lines.first().map(String::as_str).unwrap_or("diff --git");
            let line = format!(
                "{head} [squeeze: +{} −{}, {} hunk{} omitted]",
                f.added,
                f.removed,
                f.hunks,
                if f.hunks == 1 { "" } else { "s" }
            );
            used += char_len(&line) + 1;
            out.push(line);
        }
    }
    join_lines(&out, text.ends_with('\n'))
}

/// The `git-diff` filter.
pub fn git_diff(text: &str, max_chars: usize) -> String {
    let shrunk = shrink_context(text);
    if char_len(&shrunk) > max_chars {
        summarize_beyond_budget(&shrunk, max_chars.saturating_mul(3) / 4)
    } else {
        shrunk
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/src/a.rs b/src/a.rs
index 1111111..2222222 100644
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,12 +1,12 @@
 line1
 line2
 line3
-old4
+new4
 line5
 line6
 line7
 line8
-old9
+new9
 line10
 line11
 line12
";

    #[test]
    fn shrinks_context() {
        let out = git_diff(DIFF, 100_000);
        assert_eq!(
            out,
            "diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,12 +1,12 @@
 line3
-old4
+new4
 line5
⋯ 2 unchanged lines
 line8
-old9
+new9
 line10
"
        );
        assert_eq!(git_diff(&out, 100_000), out);
    }

    #[test]
    fn short_middle_runs_kept() {
        let d = "@@ -1,5 +1,5 @@\n-a\n+b\n x\n y\n-c\n+d\n";
        assert_eq!(shrink_context(d), d);
    }

    #[test]
    fn summarizes_over_budget() {
        let mut big = String::new();
        for f in 0..20 {
            big.push_str(&format!(
                "diff --git a/f{f} b/f{f}\n--- a/f{f}\n+++ b/f{f}\n@@ -1,3 +1,3 @@\n"
            ));
            for k in 0..30 {
                big.push_str(&format!(
                    "-old line {k} of file {f}\n+new line {k} of file {f}\n"
                ));
            }
        }
        let out = git_diff(&big, 4000);
        assert!(out.contains("diff --git a/f0 b/f0\n"));
        assert!(out.contains("diff --git a/f19 b/f19 [squeeze: +30 −30, 1 hunk omitted]"));
        assert!(char_len(&out) < 4000);
        assert_eq!(git_diff(&out, 4000), out);
    }

    #[test]
    fn plain_unified_diff() {
        let d = "--- a.txt\n+++ b.txt\n@@ -1,6 +1,6 @@\n a\n b\n c\n-d\n+D\n e\n f\n";
        assert_eq!(
            shrink_context(d),
            "--- a.txt\n+++ b.txt\n@@ -1,6 +1,6 @@\n c\n-d\n+D\n e\n"
        );
    }
}
