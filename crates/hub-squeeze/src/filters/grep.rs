//! `grep`: cap matching lines per file for `rg`/`grep -n` style output
//! (`path:line:text`, context `path-line-text`, or rg `--heading` blocks).

use std::collections::HashMap;

use once_cell::sync::Lazy;
use regex::Regex;

use crate::util::{is_marker, join_lines};

/// Lines kept per file.
pub const PER_FILE: usize = 20;

static FLAT: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^([^:\s][^:]*?):(\d+):").expect("static regex"));
static NUMBERED: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\d+[:-]").expect("static regex"));

/// Determine which file each line belongs to (None = structural line).
fn assign_files<'a>(lines: &[&'a str]) -> Vec<Option<&'a str>> {
    let mut owner: Vec<Option<&'a str>> = Vec::with_capacity(lines.len());
    let mut current: Option<&'a str> = None;
    let mut heading: Option<&'a str> = None;
    for (i, &l) in lines.iter().enumerate() {
        if l.is_empty() || l == "--" || is_marker(l) {
            if l.is_empty() {
                heading = None;
            }
            owner.push(None);
            continue;
        }
        if let Some(c) = FLAT.captures(l) {
            let f = c.get(1).map_or("", |m| m.as_str());
            current = Some(f);
            owner.push(current);
            continue;
        }
        if let Some(cur) = current {
            // Context line `path-12-text` for the current file.
            if let Some(rest) = l.strip_prefix(cur).and_then(|r| r.strip_prefix('-')) {
                if NUMBERED.is_match(rest) {
                    owner.push(current);
                    continue;
                }
            }
        }
        if NUMBERED.is_match(l) {
            if let Some(h) = heading {
                owner.push(Some(h));
                continue;
            }
        }
        // rg --heading: a file name followed by numbered lines.
        if lines.get(i + 1).is_some_and(|n| NUMBERED.is_match(n)) {
            heading = Some(l);
        }
        owner.push(None);
    }
    owner
}

/// The `grep` filter.
pub fn grep(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let owner = assign_files(&lines);
    let mut totals: HashMap<&str, usize> = HashMap::new();
    for f in owner.iter().flatten() {
        *totals.entry(f).or_insert(0) += 1;
    }
    if totals.values().all(|&n| n <= PER_FILE) {
        return text.to_string();
    }
    let total: usize = totals.values().sum();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut skipping = false;
    let mut kept = 0usize;
    for (l, o) in lines.iter().zip(owner.iter()) {
        match o {
            Some(f) => {
                let k = seen.entry(f).or_insert(0);
                *k += 1;
                if *k > PER_FILE {
                    if *k == PER_FILE + 1 {
                        let n = totals.get(f).copied().unwrap_or(0) - PER_FILE;
                        out.push(format!("… {n} more matches in {f}"));
                    }
                    skipping = true;
                    continue;
                }
                skipping = false;
                kept += 1;
                out.push(l.to_string());
            }
            None => {
                if skipping && *l == "--" {
                    continue;
                }
                out.push(l.to_string());
            }
        }
    }
    out.push(format!(
        "[squeeze: showing {kept} of {total} lines from {} files; max {PER_FILE} per file]",
        totals.len()
    ));
    join_lines(&out, text.ends_with('\n'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_per_file() {
        let mut s = String::new();
        for i in 1..=30 {
            s.push_str(&format!("src/a.rs:{i}:    let x{i} = foo();\n"));
        }
        s.push_str("src/b.rs:3:foo()\n");
        let out = grep(&s);
        assert!(out.contains("src/a.rs:20:"));
        assert!(!out.contains("src/a.rs:21:"));
        assert!(out.contains("… 10 more matches in src/a.rs\nsrc/b.rs:3:foo()"));
        assert!(out.ends_with("[squeeze: showing 21 of 31 lines from 2 files; max 20 per file]\n"));
        assert_eq!(grep(&out), out);
    }

    #[test]
    fn heading_mode() {
        let mut s = String::from("src/a.rs\n");
        for i in 1..=25 {
            s.push_str(&format!("{i}:match {i}\n"));
        }
        s.push_str("\nsrc/b.rs\n1:x\n");
        let out = grep(&s);
        assert!(out.contains("20:match 20\n… 5 more matches in src/a.rs\n\nsrc/b.rs\n1:x"));
        assert_eq!(grep(&out), out);
    }

    #[test]
    fn small_output_unchanged() {
        let s = "a.rs:1:x\nb.rs:2:y\n";
        assert_eq!(grep(s), s);
    }
}
