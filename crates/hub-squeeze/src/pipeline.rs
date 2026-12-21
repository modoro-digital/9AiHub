//! The per-text pipeline: normalize → shape filter → dedupe → truncate,
//! iterated to a fixpoint so that squeezing is idempotent.

use crate::detect::{kind_from_hint, sniff, Kind};
use crate::filters;
use crate::normalize::normalize;
use crate::truncate::truncate;
use crate::util::char_len;

/// Result of squeezing one text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Squeezed {
    pub text: String,
    /// Filters that changed something, in first-use order.
    pub filters: Vec<&'static str>,
}

impl Squeezed {
    /// Did the text change?
    pub fn changed(&self, original: &str) -> bool {
        self.text != original
    }
}

const MAX_ROUNDS: usize = 8;

fn note(filters: &mut Vec<&'static str>, name: &'static str) {
    if !filters.contains(&name) {
        filters.push(name);
    }
}

fn round(text: &str, hint: Option<&str>, max_chars: usize, used: &mut Vec<&'static str>) -> String {
    let mut cur = normalize(text);
    if cur != text {
        note(used, "normalize");
    }
    let hinted = hint.and_then(kind_from_hint);
    let mut effective = hinted.unwrap_or(Kind::Generic);
    let mut applied = false;
    if let Some(k) = hinted {
        let next = filters::apply(k, &cur, max_chars);
        if next != cur {
            note(used, k.filter_name());
            cur = next;
            applied = true;
        }
    }
    if !applied {
        let k = sniff(&cur);
        if k != Kind::Generic && Some(k) != hinted {
            let next = filters::apply(k, &cur, max_chars);
            if next != cur {
                note(used, k.filter_name());
                cur = next;
                effective = k;
            }
        }
    }
    // Structured outputs carry identity on every line (paths, line numbers,
    // hashes): collapsing "similar" lines there would lose information.
    let dedupe_ok = matches!(effective, Kind::Generic | Kind::Test | Kind::Build)
        && matches!(sniff(&cur), Kind::Generic | Kind::Test | Kind::Build);
    let next = if dedupe_ok {
        filters::dedupe(&cur)
    } else {
        cur.clone()
    };
    if next != cur {
        note(used, "dedupe");
        cur = next;
    }
    let next = truncate(&cur, max_chars);
    if next != cur {
        note(used, "truncate");
        cur = next;
    }
    cur
}

/// Squeeze one tool-result text. `hint` is the shell command (or the tool
/// name when there is no command). Never returns a longer text.
pub fn squeeze_text(text: &str, hint: Option<&str>, max_chars: usize) -> Squeezed {
    let mut used = Vec::new();
    let mut cur = text.to_string();
    for _ in 0..MAX_ROUNDS {
        let next = round(&cur, hint, max_chars, &mut used);
        if next == cur {
            break;
        }
        cur = next;
    }
    if char_len(&cur) >= char_len(text) {
        return Squeezed {
            text: text.to_string(),
            filters: Vec::new(),
        };
    }
    Squeezed {
        text: cur,
        filters: used,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_longer() {
        let s = "a\nb\nc\n";
        let r = squeeze_text(s, Some("cargo test"), 24_000);
        assert_eq!(r.text, s);
        assert!(r.filters.is_empty());
    }

    #[test]
    fn idempotent_simple() {
        let s = "\u{1b}[32mok\u{1b}[0m\nretry 1\nretry 2\nretry 3\n";
        let once = squeeze_text(s, None, 24_000);
        assert_eq!(once.text, "ok\nretry 1 [×3]\n");
        assert_eq!(squeeze_text(&once.text, None, 24_000).text, once.text);
        assert_eq!(once.filters, vec!["normalize", "dedupe"]);
    }
}
