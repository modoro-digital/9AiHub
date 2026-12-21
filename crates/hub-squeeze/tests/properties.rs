//! Property-style tests (deterministic pseudo-random inputs, no extra deps)
//! and a throughput check.

use std::time::Instant;

use hub_squeeze::squeeze_text;

/// Tiny deterministic xorshift generator.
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
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[(self.next() % xs.len() as u64) as usize]
    }
}

const PIECES: &[&str] = &[
    "test foo::bar ... ok",
    "test foo::baz ... FAILED",
    "   Compiling serde v1.0.1",
    "warning: unused import",
    "  --> src/lib.rs:1:5",
    "diff --git a/x b/x",
    "@@ -1,4 +1,4 @@",
    " context",
    "-removed",
    "+added",
    "",
    "",
    "   ",
    "\u{1b}[31mred\u{1b}[0m",
    "10%\r50%\r100%",
    "src/a.rs:12:let x = 1;",
    "./node_modules/x/index.js",
    "commit 0123456789abcdef0123456789abcdef01234567",
    "Author: A <a@b.c>",
    "    subject line",
    "Changes not staged for commit:",
    "\tmodified:   a.rs",
    "[squeeze: 3 lines omitted]",
    "… 4 more in src/",
    "⋯ 2 unchanged lines",
    "retry 1",
    "retry 2",
    "retry 3",
    "├── src",
    "│   └── main.rs",
    "日本語のテキスト 123",
    "PASS src/a.test.ts",
    "  ✓ works (1 ms)",
    "npm WARN deprecated x@1",
    "--- PASS: TestX (0.00s)",
];

const HINTS: &[Option<&str>] = &[
    None,
    Some("cargo test"),
    Some("git diff"),
    Some("git status"),
    Some("git log"),
    Some("npm install"),
    Some("ls -R"),
    Some("rg foo"),
    Some("Grep"),
    Some("echo"),
];

fn random_text(rng: &mut Rng) -> String {
    let n = (rng.next() % 600) as usize;
    let mut s = String::new();
    for _ in 0..n {
        // Runs of the same piece make dedupe/listing/grep caps kick in.
        let piece = rng.pick(PIECES);
        let reps = 1 + (rng.next() % 4) as usize;
        for _ in 0..reps {
            s.push_str(piece);
            match rng.next() % 10 {
                0 => s.push('\r'),
                1 => s.push_str("  "),
                _ => {}
            }
            s.push('\n');
        }
    }
    s
}

#[test]
fn never_longer_and_idempotent_on_random_inputs() {
    let mut rng = Rng(0x9A14_B5EE);
    for case in 0..400 {
        let text = random_text(&mut rng);
        let hint = HINTS[case % HINTS.len()];
        let max = [300usize, 2_000, 24_000][case % 3];
        let once = squeeze_text(&text, hint, max);
        assert!(
            once.text.chars().count() <= text.chars().count(),
            "case {case}: longer output"
        );
        let twice = squeeze_text(&once.text, hint, max);
        assert_eq!(
            twice.text, once.text,
            "case {case} (hint {hint:?}, max {max}) not idempotent"
        );
        if once.text != text {
            assert!(once.text.chars().count() < text.chars().count());
            assert!(!once.filters.is_empty());
        }
    }
}

#[test]
fn unicode_and_edge_inputs() {
    for s in [
        "",
        "\n",
        "\r\n",
        "é",
        "\u{1b}[",
        "\u{1b}]8;;",
        "a\rb\rc",
        "[×3]",
        " [×]",
    ] {
        let out = squeeze_text(s, Some("cargo test"), 10);
        assert!(out.text.chars().count() <= s.chars().count());
    }
}

fn megabyte() -> String {
    let dir = format!("{}/tests/fixtures", env!("CARGO_MANIFEST_DIR"));
    let mut all = String::new();
    for f in [
        "cargo_test.txt",
        "pytest.txt",
        "npm_install.txt",
        "rg.txt",
        "ls_r.txt",
        "git_diff.txt",
    ] {
        all.push_str(&std::fs::read_to_string(format!("{dir}/{f}")).expect("fixture"));
    }
    let mut s = String::with_capacity(1 << 20);
    while s.len() < 1 << 20 {
        s.push_str(&all);
    }
    s
}

/// 1 MB of mixed tool output must squeeze in < 50 ms (release build).
#[test]
#[cfg_attr(debug_assertions, ignore = "timing is only meaningful in release")]
fn one_megabyte_under_50ms() {
    let input = megabyte();
    for hint in [
        None,
        Some("cargo test"),
        Some("npm install"),
        Some("rg x"),
        Some("ls -R"),
    ] {
        // Warm up lazily compiled regexes, then take the best of 3 runs
        // (other tests run in parallel threads and add noise).
        let mut out = squeeze_text(&input, hint, 24_000);
        let mut ms = f64::MAX;
        for _ in 0..3 {
            let t = Instant::now();
            out = squeeze_text(&input, hint, 24_000);
            ms = ms.min(t.elapsed().as_secs_f64() * 1000.0);
        }
        println!(
            "1 MB with hint {hint:?}: {ms:.1} ms -> {} chars",
            out.text.chars().count()
        );
        assert!(ms < 50.0, "too slow: {ms:.1} ms for hint {hint:?}");
    }
}

/// Same workload in debug builds: just make sure it finishes.
#[test]
fn one_megabyte_completes() {
    let input = megabyte();
    let out = squeeze_text(&input, None, 24_000);
    assert!(out.text.chars().count() <= 24_000);
}
