//! `normalize`: terminal-noise cleanup applied to every squeezed result.
//!
//! - strips ANSI escape sequences (CSI, OSC, DCS/APC/PM/SOS strings, 2-byte ESC);
//! - collapses carriage-return progress redraws (keeps the text after the last
//!   `\r` in a line; a CRLF line ending is not a redraw);
//! - trims trailing whitespace on each line;
//! - collapses runs of more than two blank lines into one and drops
//!   leading/trailing blank lines.

use std::borrow::Cow;

/// Remove ANSI/VT escape sequences.
pub fn strip_ansi(s: &str) -> Cow<'_, str> {
    if !s.contains(['\u{1b}', '\u{9b}']) {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    skip_csi(&mut chars);
                }
                Some(']') | Some('P') | Some('X') | Some('^') | Some('_') => {
                    chars.next();
                    skip_string(&mut chars);
                }
                Some('(') | Some(')') | Some('*') | Some('+') | Some('#') | Some('%') => {
                    chars.next();
                    chars.next();
                }
                Some(n) if ('\u{40}'..='\u{7e}').contains(&n) || n == '=' || n == '>' => {
                    chars.next();
                }
                _ => {}
            },
            '\u{9b}' => skip_csi(&mut chars),
            _ => out.push(c),
        }
    }
    Cow::Owned(out)
}

fn skip_csi<I: Iterator<Item = char>>(chars: &mut std::iter::Peekable<I>) {
    // Parameter bytes 0x30–0x3F, intermediate bytes 0x20–0x2F, final 0x40–0x7E.
    while let Some(&n) = chars.peek() {
        chars.next();
        if ('\u{40}'..='\u{7e}').contains(&n) {
            return;
        }
        if !('\u{20}'..='\u{3f}').contains(&n) {
            // Malformed sequence: stop consuming.
            return;
        }
    }
}

fn skip_string<I: Iterator<Item = char>>(chars: &mut std::iter::Peekable<I>) {
    // Terminated by BEL or ST (ESC \).
    while let Some(n) = chars.next() {
        if n == '\u{7}' {
            return;
        }
        if n == '\u{1b}' {
            if chars.peek() == Some(&'\\') {
                chars.next();
            }
            return;
        }
        if n == '\n' {
            // Unterminated: never swallow past the end of a line.
            return;
        }
    }
}

/// Resolve carriage-return redraws in one line (without its `\n`).
pub fn collapse_cr(line: &str) -> &str {
    let line = line.strip_suffix('\r').unwrap_or(line);
    if !line.contains('\r') {
        return line;
    }
    line.rsplit('\r')
        .find(|seg| !seg.trim().is_empty())
        .unwrap_or("")
}

/// The full `normalize` step.
pub fn normalize(s: &str) -> String {
    let s = strip_ansi(s);
    let trailing_newline = s.ends_with('\n');
    let mut out = String::with_capacity(s.len());
    let mut blanks = 0usize;
    for raw in s.split('\n') {
        let line = collapse_cr(raw).trim_end();
        if line.is_empty() {
            blanks += 1;
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
            let keep = if blanks > 2 { 1 } else { blanks };
            for _ in 0..keep {
                out.push('\n');
            }
        }
        blanks = 0;
        out.push_str(line);
    }
    if trailing_newline && !out.is_empty() {
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_csi_and_osc() {
        let s = "\u{1b}[1m\u{1b}[32mok\u{1b}[0m \u{1b}]8;;http://x\u{7}link\u{1b}]8;;\u{7} \u{1b}[2K\u{1b}[1Gdone";
        assert_eq!(strip_ansi(s), "ok link done");
    }

    #[test]
    fn strips_osc_with_st() {
        assert_eq!(strip_ansi("a\u{1b}]0;title\u{1b}\\b"), "ab");
    }

    #[test]
    fn cr_redraws_keep_last() {
        assert_eq!(collapse_cr("  10%\r  50%\r 100% done"), " 100% done");
        assert_eq!(collapse_cr("line\r"), "line");
        assert_eq!(collapse_cr("abc\r\r"), "abc");
    }

    #[test]
    fn crlf_is_not_redraw() {
        assert_eq!(normalize("a\r\nb\r\n"), "a\nb\n");
    }

    #[test]
    fn trims_and_collapses_blanks() {
        let s = "\n\na  \n\n\n\n\nb\t\n\nc\n\n\n";
        assert_eq!(normalize(s), "a\n\nb\n\nc\n");
    }

    #[test]
    fn keeps_two_blank_lines() {
        assert_eq!(normalize("a\n\n\nb"), "a\n\n\nb");
    }

    #[test]
    fn idempotent() {
        let s = "\u{1b}[31mx\u{1b}[0m  \r\n\n\n\n y\r 50%\r100%\n";
        let once = normalize(s);
        assert_eq!(normalize(&once), once);
    }
}
