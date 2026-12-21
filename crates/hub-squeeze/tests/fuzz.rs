//! Multibyte fuzzing of every filter (QA Q1 / security S1).
//!
//! Generates tool outputs shaped like each filter's input (git log/diff/status,
//! test output, build logs, listings, grep) and salts them with CJK, emoji,
//! combining marks, box-drawing characters and ANSI escapes at random char
//! positions, including inside dates, hashes and connectors. Asserts that
//! Squeeze never panics, never makes the text longer and is idempotent.
//! Deterministic: a fixed-seed xorshift generator, no extra dependencies.

use std::panic::{catch_unwind, AssertUnwindSafe};

use hub_ir::{ChatRequest, ContentPart, Message, Role};
use hub_squeeze::{squeeze_request, squeeze_text, SqueezeConfig, PANIC_GUARD};
use serde_json::json;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.below(xs.len())]
    }
    fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }
}

/// Multibyte and control "salt": 2-, 3- and 4-byte chars, combining marks,
/// ZWJ sequences, box drawing, ANSI and OSC escapes, CR.
const SALT: &[&str] = &[
    "é",
    "ß",
    "日",
    "本語",
    "テスト",
    "한",
    "😀",
    "👩\u{200d}💻",
    "🇻🇳",
    "e\u{301}",
    "\u{301}",
    "\u{0323}\u{0302}",
    "\u{200b}",
    "\u{feff}",
    "│",
    "├── ",
    "└── ",
    "─",
    "…",
    "⋯",
    "×",
    "[×",
    "\u{1b}[31m",
    "\u{1b}[0m",
    "\u{1b}[1;32m",
    "\u{1b}]8;;http://x\u{7}",
    "\u{1b}[",
    "\r",
    "\t",
    " <",
    ":",
    "-",
    "\u{0}",
    "\u{7f}",
];

const WORDS: &[&str] = &[
    "src",
    "lib.rs",
    "main",
    "foo",
    "bar_baz",
    "テスト",
    "données",
    "😀ok",
    "x̃",
    "12",
    "2026-12-21",
    "a.rs:12:5",
    "node_modules",
    "target",
    ".git",
];

fn word(r: &mut Rng) -> String {
    if r.chance(3) {
        r.pick(SALT).to_string()
    } else {
        r.pick(WORDS).to_string()
    }
}

fn phrase(r: &mut Rng) -> String {
    let n = 1 + r.below(5);
    (0..n).map(|_| word(r)).collect::<Vec<_>>().join(" ")
}

fn hex(r: &mut Rng, len: usize) -> String {
    let mut s = String::new();
    while s.len() < len {
        s.push_str(&format!("{:016x}", r.next()));
    }
    s.truncate(len);
    s
}

fn date(r: &mut Rng) -> String {
    let base = if r.chance(2) {
        format!("2026-12-{:02} 10:00:00 +0700", 1 + r.below(28))
    } else {
        format!("Mon Dec {} 10:00:00 2026 +0700", 1 + r.below(28))
    };
    salt_at_every_kind_of_offset(r, &base)
}

/// Insert a salt string at a random char offset (often in the first 12
/// chars, where fixed-width parsers look).
fn salt_at_every_kind_of_offset(r: &mut Rng, s: &str) -> String {
    if r.chance(2) {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let at = if r.chance(2) {
        r.below(chars.len().min(12) + 1)
    } else {
        r.below(chars.len() + 1)
    };
    let mut out: String = chars[..at].iter().collect();
    out.push_str(r.pick(SALT));
    out.extend(&chars[at..]);
    out
}

fn git_log(r: &mut Rng) -> String {
    let mut s = String::new();
    for _ in 0..(2 + r.below(12)) {
        s.push_str(&format!("commit {}", hex(r, 40)));
        if r.chance(3) {
            s.push_str(&format!(" (HEAD -> {})", phrase(r)));
        }
        s.push('\n');
        if r.chance(5) {
            s.push_str("Merge: 0123456 789abcd\n");
        }
        s.push_str(&format!("Author: {} <{}@x.io>\n", phrase(r), word(r)));
        s.push_str(&format!("Date:   {}\n\n", date(r)));
        for _ in 0..(1 + r.below(4)) {
            s.push_str(&format!("    {}\n", phrase(r)));
        }
        s.push('\n');
    }
    s
}

fn git_diff(r: &mut Rng) -> String {
    let mut s = String::new();
    for _ in 0..(1 + r.below(4)) {
        let f = word(r);
        s.push_str(&format!(
            "diff --git a/{f} b/{f}\nindex 0123456..789abcd 100644\n--- a/{f}\n+++ b/{f}\n"
        ));
        for _ in 0..(1 + r.below(3)) {
            s.push_str(&format!(
                "@@ -1,{} +1,{} @@ {}\n",
                r.below(40),
                r.below(40),
                phrase(r)
            ));
            for _ in 0..(3 + r.below(25)) {
                let p = r.pick(&[" ", " ", " ", "+", "-"]);
                s.push_str(&format!("{p}{}\n", phrase(r)));
            }
        }
    }
    s
}

fn git_status(r: &mut Rng) -> String {
    let mut s = format!("On branch {}\n", word(r));
    s.push_str("Changes to be committed:\n  (use \"git restore --staged <file>...\" to unstage)\n");
    for _ in 0..(1 + r.below(8)) {
        s.push_str(&format!("\tmodified:   {}\n", phrase(r)));
    }
    s.push_str("\nChanges not staged for commit:\n");
    for _ in 0..(1 + r.below(8)) {
        let k = r.pick(&["modified", "deleted", "new file", "renamed"]);
        s.push_str(&format!("\t{k}:   {}\n", phrase(r)));
    }
    s.push_str("\nUntracked files:\n");
    for _ in 0..r.below(8) {
        s.push_str(&format!("\t{}\n", phrase(r)));
    }
    s
}

fn test_output(r: &mut Rng) -> String {
    let mut s = format!("running {} tests\n", r.below(100));
    for _ in 0..(5 + r.below(60)) {
        let line = match r.below(6) {
            0 => format!("test {}::{} ... ok", word(r), word(r)),
            1 => format!("test {} ... FAILED", phrase(r)),
            2 => format!("PASS {}", phrase(r)),
            3 => format!("  ✓ {} ({} ms)", phrase(r), r.below(9)),
            4 => format!("--- PASS: Test{} (0.00s)", word(r)),
            _ => format!("tests/{}.py::{} PASSED", word(r), word(r)),
        };
        s.push_str(&line);
        s.push('\n');
    }
    s.push_str(&format!(
        "\nthread '{}' panicked at {}\ntest result: FAILED. {} passed; 1 failed\n",
        word(r),
        phrase(r),
        r.below(99)
    ));
    s
}

fn build_log(r: &mut Rng) -> String {
    let mut s = String::new();
    for _ in 0..(5 + r.below(60)) {
        let line = match r.below(6) {
            0 => format!("   Compiling {} v1.0.{}", word(r), r.below(9)),
            1 => format!("warning: {}", phrase(r)),
            2 => format!("  --> {}:{}:{}", word(r), r.below(99), r.below(9)),
            3 => format!("npm WARN deprecated {}@1", word(r)),
            4 => format!("error[E0{}]: {}", r.below(999), phrase(r)),
            _ => format!(
                "Downloading {} {}%\r{}%",
                word(r),
                r.below(100),
                r.below(100)
            ),
        };
        s.push_str(&line);
        s.push('\n');
    }
    s
}

fn listing(r: &mut Rng) -> String {
    let mut s = String::new();
    match r.below(3) {
        0 => {
            s.push_str(".\n");
            for _ in 0..(5 + r.below(150)) {
                let depth = r.below(4);
                let mut prefix = String::new();
                for _ in 0..depth {
                    prefix.push_str(r.pick(&["│   ", "    ", "|   ", "│ ", "😀  "]));
                }
                let conn = r.pick(&["├── ", "└── ", "|-- ", "`-- "]);
                s.push_str(&format!("{prefix}{conn}{}\n", phrase(r)));
            }
        }
        1 => {
            for _ in 0..(2 + r.below(10)) {
                s.push_str(&format!("./{}:\n", phrase(r)));
                for _ in 0..(1 + r.below(30)) {
                    s.push_str(&format!("{}\n", phrase(r)));
                }
                s.push('\n');
            }
        }
        _ => {
            for _ in 0..(5 + r.below(200)) {
                s.push_str(&format!("./{}/{}/{}\n", word(r), word(r), word(r)));
            }
        }
    }
    s
}

fn grep(r: &mut Rng) -> String {
    let mut s = String::new();
    for _ in 0..(5 + r.below(150)) {
        let f = r.pick(&["src/a.rs", "src/日本.rs", "😀/b.ts", "c.py"]);
        s.push_str(&format!("{f}:{}:{}\n", r.below(500), phrase(r)));
    }
    s
}

fn noise(r: &mut Rng) -> String {
    let mut s = String::new();
    for _ in 0..(1 + r.below(80)) {
        for _ in 0..(1 + r.below(8)) {
            s.push_str(&word(r));
        }
        if r.chance(4) {
            s.push_str(" [×3]");
        }
        s.push('\n');
    }
    s
}

const HINTS: &[Option<&str>] = &[
    None,
    Some("git log"),
    Some("git log -p"),
    Some("git diff"),
    Some("git status"),
    Some("cargo test"),
    Some("pytest"),
    Some("npm install"),
    Some("cargo build"),
    Some("ls -R"),
    Some("tree"),
    Some("find ."),
    Some("rg foo"),
    Some("Grep"),
    Some("echo"),
];

fn sample(r: &mut Rng) -> String {
    let gens: [fn(&mut Rng) -> String; 9] = [
        git_log,
        git_diff,
        git_status,
        test_output,
        build_log,
        listing,
        grep,
        noise,
        noise,
    ];
    let mut s = gens[r.below(gens.len())](r);
    if r.chance(4) {
        // Mixed shapes in one result.
        s.push_str(&gens[r.below(gens.len())](r));
    }
    // Sprinkle salt into random lines at random char positions.
    if r.chance(2) {
        let lines: Vec<String> = s
            .split('\n')
            .map(|l| {
                if r.chance(4) {
                    salt_at_every_kind_of_offset(r, l)
                } else {
                    l.to_string()
                }
            })
            .collect();
        s = lines.join("\n");
    }
    s
}

fn check(case: usize, text: &str, hint: Option<&str>, max: usize) {
    let once =
        catch_unwind(AssertUnwindSafe(|| squeeze_text(text, hint, max))).unwrap_or_else(|_| {
            panic!("case {case}: squeeze panicked (hint {hint:?}, max {max}) on {text:?}")
        });
    let (n_in, n_out) = (text.chars().count(), once.text.chars().count());
    assert!(
        n_out <= n_in,
        "case {case}: longer output ({n_out} > {n_in})"
    );
    let twice = catch_unwind(AssertUnwindSafe(|| squeeze_text(&once.text, hint, max)))
        .unwrap_or_else(|_| panic!("case {case}: second squeeze panicked on {:?}", once.text));
    assert_eq!(
        twice.text, once.text,
        "case {case} (hint {hint:?}, max {max}) not idempotent; input {text:?}"
    );
}

#[test]
fn multibyte_fuzz_every_filter() {
    let mut r = Rng(0x0009_A14B_5EED_F00D);
    let cases = if cfg!(debug_assertions) {
        3_000
    } else {
        20_000
    };
    for case in 0..cases {
        let text = sample(&mut r);
        let hint = HINTS[r.below(HINTS.len())];
        let max = [200usize, 600, 2_000, 24_000][r.below(4)];
        check(case, &text, hint, max);
    }
}

/// Every prefix cut at every char boundary of a salted git log: covers a
/// multibyte char at every byte offset of the fixed-width fields.
#[test]
fn multibyte_at_every_offset_of_git_log_fields() {
    for salt in ["é", "日", "😀", "e\u{301}", "\u{1b}[31m"] {
        let base = "2026-12-21 10:00:00 +0700";
        let chars: Vec<char> = base.chars().collect();
        for at in 0..=chars.len() {
            let mut d: String = chars[..at].iter().collect();
            d.push_str(salt);
            d.extend(&chars[at..]);
            let mut s = String::new();
            for i in 0..6 {
                s.push_str(&format!(
                    "commit 0123456789abcdef0123456789abcdef0123456{i}\nAuthor: Dev <d@x.io>\nDate:   {d}\n\n    subject {i}\n\n"
                ));
            }
            for hint in [None, Some("git log"), Some("git diff")] {
                check(at, &s, hint, 24_000);
            }
        }
    }
}

/// QA reproduction payload (`/tmp/qa-fake/panic.json`), inlined: through
/// the request path, with the panic guard as the second line of defence.
#[test]
fn qa_panic_payload_is_squeezed_without_panic() {
    let mut log = String::new();
    for i in 0..40 {
        log.push_str(&format!(
            "commit {i:040x}\nAuthor: Dev <d@x.io>\nDate:   2026-12-2é 10:00:00\n\n    subject line number {i}\n\n"
        ));
    }
    let mut req = ChatRequest {
        model: "openrouter/ok".into(),
        messages: vec![
            Message::user_text("show log"),
            Message {
                role: Role::Assistant,
                content: vec![ContentPart::tool_use(
                    "toolu_1",
                    "Bash",
                    json!({"command": "git log"}),
                )],
            },
            Message {
                role: Role::User,
                content: vec![ContentPart::tool_result(
                    "toolu_1",
                    vec![ContentPart::text(&log)],
                    false,
                )],
            },
        ],
        ..Default::default()
    };
    let stats = squeeze_request(&mut req, &SqueezeConfig::default());
    assert!(!stats.filters.iter().any(|f| f == PANIC_GUARD), "{stats:?}");
    assert!(stats.filters.iter().any(|f| f == "git-log"), "{stats:?}");
    assert_eq!(stats.results_squeezed, 1);
    let out = req.messages[2].content[0].plain_text();
    assert!(
        out.contains("0000000000 subject line number 0 (Dev, 2026-12-2é 10:00:00)"),
        "{out}"
    );

    // If the QA asset is around, run the original bytes too.
    if let Ok(raw) = std::fs::read_to_string("/tmp/qa-fake/panic.json") {
        let v: serde_json::Value = serde_json::from_str(&raw).expect("panic.json");
        for m in v["messages"].as_array().into_iter().flatten() {
            for p in m["content"].as_array().into_iter().flatten() {
                if let Some(text) = p["content"].as_str() {
                    check(0, text, Some("git log"), 24_000);
                }
            }
        }
    }
}
