//! `test-output`: drop passing-test lines from cargo test / nextest, pytest,
//! jest / vitest / mocha and go test; keep failures, panics, assertion diffs
//! and summaries; insert one `[squeeze: N passing tests omitted]` marker.

use once_cell::sync::Lazy;
use regex::Regex;

use super::build_log::CARGO_NOISE;
use crate::util::{is_marker, join_lines, tidy_blank_lines};

/// Lines that each report one passing test.
static PASSING: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?x)
        ^test\ .+\ \.\.\.\ ok(?:\ <[\d.]+s>)?$
      | ^\s*PASS\ \[\s*[\d.]+m?s\]\s+\S
      | ^\S+::\S.*\sPASSED(?:\s+\[\s*\d+%\])?$
      | ^PASSED\ \S+::\S+
      | ^\s*(?:✓|✔|√)\s
      | ^\s*PASS\s+\S
      | ^\s*---\ PASS:\ \S+
      | ^\s*ok\s+\d+\s+-\s
    ",
    )
    .expect("static regex")
});

/// Lines that are pure runner chatter (not counted as tests).
static CHATTER: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?x)
        ^\s*===\ (?:RUN|PAUSE|CONT|NAME)\s
      | ^running\ 0\ tests$
      | ^test\ result:\ ok\.\ 0\ passed;\ 0\ failed;
    ",
    )
    .expect("static regex")
});

/// Start of a new test binary / suite: markers are counted per section.
static SECTION: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^running \d+ tests?$").expect("static regex"));

fn marker(n: usize) -> String {
    format!(
        "[squeeze: {n} passing test{} omitted]",
        if n == 1 { "" } else { "s" }
    )
}

/// The `test-output` filter.
pub fn test_output(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    // (index in `out`, passing tests counted there)
    let mut markers: Vec<(usize, usize)> = Vec::new();
    let mut section_open = false;
    let mut chatter_dropped = false;
    for line in text.lines() {
        if is_marker(line) {
            out.push(line.to_string());
            continue;
        }
        if SECTION.is_match(line) {
            section_open = false;
        }
        if PASSING.is_match(line) {
            match markers.last_mut() {
                Some((_, n)) if section_open => *n += 1,
                _ => {
                    markers.push((out.len(), 1));
                    out.push(String::new());
                    section_open = true;
                }
            }
            continue;
        }
        if CARGO_NOISE.is_match(line) || CHATTER.is_match(line) {
            chatter_dropped = true;
            continue;
        }
        out.push(line.to_string());
    }
    for &(i, n) in &markers {
        out[i] = marker(n);
    }
    if markers.is_empty() && !chatter_dropped {
        return text.to_string();
    }
    let out = tidy_blank_lines(out);
    join_lines(&out, text.ends_with('\n'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_failure_kept() {
        let s = "   Compiling demo v0.1.0 (/tmp/demo)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.50s
     Running unittests src/lib.rs (target/debug/deps/demo-abc)

running 4 tests
test a ... ok
test b ... ok
test c ... FAILED
test d ... ok

failures:

---- c stdout ----
thread 'c' panicked at src/lib.rs:10:5:
assertion `left == right` failed
  left: 1
 right: 2

failures:
    c

test result: FAILED. 3 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
";
        let out = test_output(s);
        assert!(out.contains("[squeeze: 3 passing tests omitted]"));
        assert!(out.contains("test c ... FAILED"));
        assert!(out.contains("assertion `left == right` failed\n  left: 1\n right: 2"));
        assert!(out.contains("test result: FAILED. 3 passed; 1 failed"));
        assert!(!out.contains("test a ... ok"));
        assert_eq!(test_output(&out), out);
    }

    #[test]
    fn jest_and_go() {
        let s = "PASS src/a.test.ts\n  ✓ adds (2 ms)\n  ✕ subtracts (3 ms)\n=== RUN   TestX\n--- PASS: TestX (0.00s)\n--- FAIL: TestY (0.01s)\n";
        let out = test_output(s);
        assert_eq!(
            out,
            "[squeeze: 3 passing tests omitted]\n  ✕ subtracts (3 ms)\n--- FAIL: TestY (0.01s)\n"
        );
    }

    #[test]
    fn pytest_verbose() {
        let s = "tests/test_a.py::test_ok PASSED                     [ 50%]\ntests/test_a.py::test_bad FAILED                    [100%]\n";
        assert_eq!(
            test_output(s),
            "[squeeze: 1 passing test omitted]\ntests/test_a.py::test_bad FAILED                    [100%]\n"
        );
    }
}
