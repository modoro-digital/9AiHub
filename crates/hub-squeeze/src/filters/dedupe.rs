//! `dedupe`: collapse runs of 3+ consecutive identical lines (identical after
//! replacing digit runs, so timestamps and counters do not defeat it) into the
//! first line plus `[×N]`.

use crate::util::{is_marker, join_lines};

/// Runs shorter than this are left alone.
pub const MIN_RUN: usize = 3;

/// Split a trailing ` [×N]` annotation off a line.
fn split_count(line: &str) -> (&str, usize) {
    if let Some(stripped) = line.strip_suffix(']') {
        if let Some(i) = stripped.rfind(" [×") {
            if let Ok(n) = stripped[i + " [×".len()..].parse::<usize>() {
                return (&line[..i], n);
            }
        }
    }
    (line, 1)
}

/// Equal after collapsing every ASCII digit run to a single placeholder.
fn digit_insensitive_eq(a: &str, b: &str) -> bool {
    let mut x = a.bytes().peekable();
    let mut y = b.bytes().peekable();
    loop {
        match (x.next(), y.next()) {
            (None, None) => return true,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                while x.peek().is_some_and(u8::is_ascii_digit) {
                    x.next();
                }
                while y.peek().is_some_and(u8::is_ascii_digit) {
                    y.next();
                }
            }
            (Some(p), Some(q)) if p == q => {}
            _ => return false,
        }
    }
}

fn same(a: &str, b: &str) -> bool {
    if a.trim().is_empty() || b.trim().is_empty() {
        return false;
    }
    if a.len() < 4 || b.len() < 4 {
        return a == b;
    }
    digit_insensitive_eq(a, b)
}

/// The `dedupe` filter.
pub fn dedupe(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut changed = false;
    let mut i = 0;
    while i < lines.len() {
        let (base, mut count) = split_count(lines[i]);
        if is_marker(lines[i]) {
            out.push(lines[i].to_string());
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < lines.len() && !is_marker(lines[j]) {
            let (b, n) = split_count(lines[j]);
            if !same(base, b) {
                break;
            }
            count += n;
            j += 1;
        }
        if j - i >= MIN_RUN || (j - i >= 2 && count >= MIN_RUN && count > j - i) {
            out.push(format!("{base} [×{count}]"));
            changed = true;
        } else {
            out.extend(lines[i..j].iter().map(|s| s.to_string()));
        }
        i = j;
    }
    if !changed {
        return text.to_string();
    }
    join_lines(&out, text.ends_with('\n'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapses_runs() {
        let s = "start\n[10:00:01] retrying\n[10:00:02] retrying\n[10:00:03] retrying\nend\n";
        assert_eq!(dedupe(s), "start\n[10:00:01] retrying [×3]\nend\n");
    }

    #[test]
    fn short_runs_kept() {
        let s = "a line\na line\nb\n";
        assert_eq!(dedupe(s), s);
    }

    #[test]
    fn short_lines_need_exact_match() {
        let s = "}1\n}2\n}3\n";
        assert_eq!(dedupe(s), s);
    }

    #[test]
    fn idempotent_merges_counts() {
        let s = "item 1\nitem 2\nitem 3\n";
        let once = dedupe(s);
        assert_eq!(once, "item 1 [×3]\n");
        assert_eq!(dedupe(&once), once);
    }
}
