//! Small text helpers shared by the filters.

/// Prefix used by every marker line Squeeze inserts.
pub const MARKER: &str = "[squeeze:";

/// Number of Unicode scalar values in `s` (what Squeeze calls "chars").
pub fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// True for lines Squeeze inserted itself. Filters pass these through
/// verbatim and never count them, which keeps the pipeline idempotent.
pub fn is_marker(line: &str) -> bool {
    line.contains(MARKER) || line.trim_start().starts_with('…') || line.starts_with('⋯')
}

/// Join lines with `\n`, keeping a trailing newline when the source had one.
pub fn join_lines<S: AsRef<str>>(lines: &[S], trailing_newline: bool) -> String {
    let cap = lines.iter().map(|l| l.as_ref().len() + 1).sum();
    let mut out = String::with_capacity(cap);
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(l.as_ref());
    }
    if trailing_newline && !out.is_empty() {
        out.push('\n');
    }
    out
}

/// Collapse every run of two or more blank lines into a single blank line,
/// and drop leading/trailing blank lines. Used after filters remove lines.
pub fn tidy_blank_lines(lines: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut pending_blank = false;
    for l in lines {
        if l.trim().is_empty() {
            pending_blank = !out.is_empty();
            continue;
        }
        if pending_blank {
            out.push(String::new());
            pending_blank = false;
        }
        out.push(l);
    }
    out
}

/// Largest byte index `<= idx` that lies on a char boundary of `s`.
pub fn floor_char_boundary(s: &str, idx: usize) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    let mut i = idx;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Smallest byte index `>= idx` that lies on a char boundary of `s`.
pub fn ceil_char_boundary(s: &str, idx: usize) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    let mut i = idx;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_detected() {
        assert!(is_marker("[squeeze: 3 lines omitted]"));
        assert!(is_marker("… 4 more in src/"));
        assert!(is_marker("⋯ 3 unchanged lines"));
        assert!(!is_marker("src/main.rs"));
    }

    #[test]
    fn tidy_collapses_blank_runs() {
        let v = vec!["", "a", "", "", "b", ""]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(tidy_blank_lines(v), vec!["a", "", "b"]);
    }

    #[test]
    fn char_boundaries() {
        let s = "aé b";
        assert_eq!(floor_char_boundary(s, 2), 1);
        assert_eq!(ceil_char_boundary(s, 2), 3);
    }
}
