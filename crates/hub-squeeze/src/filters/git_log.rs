//! `git-log`: one line per commit — short hash, refs, subject, author name and
//! date; drop e-mail addresses, `Merge:` lines and collapse bodies.

use once_cell::sync::Lazy;
use regex::Regex;

use crate::util::{is_marker, join_lines};

static COMMIT: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^commit ([0-9a-f]{7,64})(.*)$").expect("static regex"));

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `Mon Dec 21 10:00:00 2026 +0700` → `2026-12-21`; ISO dates keep their date part.
fn compact_date(raw: &str) -> String {
    let toks: Vec<&str> = raw.split_whitespace().collect();
    if let Some(first) = toks.first() {
        // Boundary-safe: `get` returns None when byte 10 is inside a
        // multibyte char, and the date part must be ASCII anyway.
        if let Some(date) = first.get(..10) {
            let b = date.as_bytes();
            if b[4] == b'-' && b[7] == b'-' && date.is_ascii() {
                return date.to_string();
            }
        }
    }
    if toks.len() >= 5 {
        if let Some(m) = MONTHS.iter().position(|m| *m == toks[1]) {
            if let Ok(d) = toks[2].parse::<u32>() {
                return format!("{}-{:02}-{:02}", toks[4], m + 1, d);
            }
        }
    }
    raw.trim().to_string()
}

fn author_name(raw: &str) -> &str {
    match raw.find(" <") {
        Some(i) => raw[..i].trim(),
        None => raw.trim(),
    }
}

struct Commit {
    hash: String,
    refs: String,
    author: String,
    date: String,
    subject: String,
    body_lines: usize,
}

impl Commit {
    fn render(&self) -> String {
        let short: String = self.hash.chars().take(10).collect();
        let mut s = format!("{short}{} {}", self.refs, self.subject);
        if !self.author.is_empty() || !self.date.is_empty() {
            s.push_str(" (");
            s.push_str(&self.author);
            if !self.author.is_empty() && !self.date.is_empty() {
                s.push_str(", ");
            }
            s.push_str(&self.date);
            s.push(')');
        }
        if self.body_lines > 0 {
            s.push_str(&format!(" [+{} body lines]", self.body_lines));
        }
        s
    }
}

/// The `git-log` filter. Text without `commit <hash>` headers is unchanged.
pub fn git_log(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if !lines.iter().any(|l| COMMIT.is_match(l)) {
        return text.to_string();
    }
    let mut out: Vec<String> = Vec::with_capacity(lines.len() / 4);
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let caps = if is_marker(line) {
            None
        } else {
            COMMIT.captures(line)
        };
        let Some(caps) = caps else {
            out.push(line.to_string());
            i += 1;
            continue;
        };
        let mut c = Commit {
            hash: caps.get(1).map_or("", |m| m.as_str()).to_string(),
            refs: caps
                .get(2)
                .map_or("", |m| m.as_str())
                .trim_end()
                .to_string(),
            author: String::new(),
            date: String::new(),
            subject: String::new(),
            body_lines: 0,
        };
        i += 1;
        // Header lines.
        while i < lines.len() && !lines[i].is_empty() && !lines[i].starts_with("    ") {
            let h = lines[i];
            if let Some(v) = h.strip_prefix("Author:") {
                c.author = author_name(v).to_string();
            } else if let Some(v) = h
                .strip_prefix("Date:")
                .or_else(|| h.strip_prefix("AuthorDate:"))
            {
                c.date = compact_date(v);
            } else if h.starts_with("Merge:")
                || h.starts_with("Commit:")
                || h.starts_with("CommitDate:")
            {
                // noise
            } else {
                break;
            }
            i += 1;
        }
        // Message: blank line then 4-space indented lines (blank lines allowed inside).
        let mut msg: Vec<&str> = Vec::new();
        let mut j = i;
        while j < lines.len() && (lines[j].is_empty() || lines[j].starts_with("    ")) {
            j += 1;
        }
        // Trailing blank lines belong to the separator, not the message.
        let mut end = j;
        while end > i && lines[end - 1].is_empty() {
            end -= 1;
        }
        for l in &lines[i..end] {
            msg.push(l.trim());
        }
        let mut non_empty = msg.into_iter().filter(|l| !l.is_empty());
        c.subject = non_empty.next().unwrap_or("").to_string();
        c.body_lines = non_empty.count();
        out.push(c.render());
        i = j;
    }
    join_lines(&out, text.ends_with('\n'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapses_commits() {
        let s = "commit 0123456789abcdef0123456789abcdef01234567 (HEAD -> main, origin/main)
Author: Jane Dev <jane@example.com>
Date:   Mon Dec 21 10:00:00 2026 +0700

    feat(router): add fallback

    Longer explanation here
    spanning two lines.

commit 89abcdef0123456789abcdef0123456789abcdef
Merge: 0123456 789abcd
Author: Bob <bob@example.com>
Date:   Sun Dec 6 09:00:00 2026 +0000

    Merge branch 'x'
";
        let out = git_log(s);
        assert_eq!(
            out,
            "0123456789 (HEAD -> main, origin/main) feat(router): add fallback (Jane Dev, 2026-12-21) [+2 body lines]
89abcdef01 Merge branch 'x' (Bob, 2026-12-06)
"
        );
        assert_eq!(git_log(&out), out);
    }

    #[test]
    fn stat_lines_preserved() {
        let s = "commit 0123456789abcdef\nAuthor: A <a@b>\nDate:   2026-12-21 10:00:00 +0700\n\n    fix\n\n src/a.rs | 2 +-\n 1 file changed\n";
        assert_eq!(
            git_log(s),
            "0123456789 fix (A, 2026-12-21)\n src/a.rs | 2 +-\n 1 file changed\n"
        );
    }

    #[test]
    fn multibyte_date_does_not_panic() {
        // QA Q1 / security S1: byte 10 of the date token is inside `é`.
        for date in [
            "2026-12-2é 10:00:00",
            "2026-12-é1",
            "2026-1é-21",
            "日本-12-21",
            "2026-12-2\u{301}",
        ] {
            assert_eq!(compact_date(date), date.trim());
            let s = format!(
                "commit 0123456789abcdef\nAuthor: Dev <d@x.io>\nDate:   {date}\n\n    subject\n"
            );
            let out = git_log(&s);
            assert!(out.contains("subject"), "{out}");
        }
        assert_eq!(compact_date("2026-12-21T10:00:00é"), "2026-12-21");
    }
}
