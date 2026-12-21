//! `truncate`: hard cap. Keeps ~60% head and ~40% tail on line boundaries
//! (falls back to char boundaries for giant single lines).

use crate::util::{ceil_char_boundary, char_len, floor_char_boundary};

/// Room reserved for the marker line.
const MARKER_RESERVE: usize = 64;

/// The `truncate` step. Output never exceeds `max_chars` (for `max_chars >= 128`).
pub fn truncate(text: &str, max_chars: usize) -> String {
    let total = char_len(text);
    if total <= max_chars {
        return text.to_string();
    }
    let budget = max_chars.saturating_sub(MARKER_RESERVE);
    let head_budget = budget * 3 / 5;
    let tail_budget = budget - head_budget;

    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut head_end = 0usize; // number of lines
    let mut used = 0usize;
    while head_end < lines.len() {
        let n = char_len(lines[head_end]);
        if used + n > head_budget {
            break;
        }
        used += n;
        head_end += 1;
    }
    let mut tail_start = lines.len();
    let mut used_tail = 0usize;
    while tail_start > head_end {
        let n = char_len(lines[tail_start - 1]);
        if used_tail + n > tail_budget {
            break;
        }
        used_tail += n;
        tail_start -= 1;
    }
    let omitted = tail_start - head_end;
    // Line mode only when it keeps a reasonable share of the budget.
    if omitted > 0 && used + used_tail >= budget / 2 {
        let mut out = String::with_capacity(max_chars * 4);
        for l in &lines[..head_end] {
            out.push_str(l);
        }
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("[squeeze: {omitted} lines omitted]\n"));
        for l in &lines[tail_start..] {
            out.push_str(l);
        }
        return out;
    }
    // Char mode.
    let head_bytes = byte_index_of_char(text, head_budget);
    let tail_from = byte_index_of_char(text, total - tail_budget);
    let head = &text[..floor_char_boundary(text, head_bytes)];
    let tail = &text[ceil_char_boundary(text, tail_from)..];
    let omitted_chars = total - char_len(head) - char_len(tail);
    format!("{head}\n[squeeze: {omitted_chars} chars omitted]\n{tail}")
}

fn byte_index_of_char(s: &str, n: usize) -> usize {
    s.char_indices().nth(n).map_or(s.len(), |(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_untouched() {
        assert_eq!(truncate("abc\n", 1000), "abc\n");
    }

    #[test]
    fn head_and_tail_kept() {
        let s: String = (0..1000).map(|i| format!("line number {i}\n")).collect();
        let out = truncate(&s, 2000);
        assert!(char_len(&out) <= 2000);
        assert!(out.starts_with("line number 0\n"));
        assert!(out.ends_with("line number 999\n"));
        assert!(out.contains("lines omitted]"));
        assert_eq!(truncate(&out, 2000), out);
    }

    #[test]
    fn giant_single_line() {
        let s = "é".repeat(10_000);
        let out = truncate(&s, 1000);
        assert!(char_len(&out) <= 1000);
        assert!(out.contains("chars omitted]"));
        assert_eq!(truncate(&out, 1000), out);
    }
}
