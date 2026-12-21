//! Golden-ish tests over real tool outputs captured from cargo, pytest, go,
//! npm, git, ls and rg.

use hub_ir::{ChatRequest, ContentPart, ImageSource, Message, Role};
use hub_squeeze::{squeeze_request, squeeze_text, SqueezeConfig, SqueezeStats};
use serde_json::{json, Value};

struct Fixture {
    file: &'static str,
    tool: &'static str,
    input: fn() -> Value,
    /// Substrings that must survive squeezing (failures, errors, summaries).
    keep: &'static [&'static str],
    /// Filter expected to fire.
    filter: &'static str,
}

fn load(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

const FIXTURES: &[Fixture] = &[
    Fixture {
        file: "cargo_test.txt",
        tool: "Bash",
        input: || json!({"command": "cargo test --no-fail-fast"}),
        keep: &[
            "test tests::split_keeps_total ... FAILED",
            "---- tests::money_roundtrip stdout ----",
            "assertion `left == right` failed",
            r#"  left: Object {"cents": Number(1234), "currency": String("EUR")}"#,
            r#" right: Object {"cents": Number(1234), "currency": String("USD")}"#,
            "split lost cents",
            "test result: FAILED. 105 passed; 3 failed",
            "test result: ok. 30 passed",
            "warning: unused variable: `unused`",
            "error: 1 target failed:",
        ],
        filter: "test-output",
    },
    Fixture {
        file: "pytest.txt",
        tool: "Bash",
        input: || json!({"command": "python -m pytest -v tests"}),
        keep: &[
            "tests/test_shop.py::test_discount FAILED",
            "E       AssertionError: assert 31.95 == 32.4",
            "E       ValueError: not enough values to unpack (expected 2, got 1)",
            "E         {'num': 3} != {'num': 4}",
            "shop.py:14: ValueError",
            "3 failed, 100 passed",
        ],
        filter: "test-output",
    },
    Fixture {
        file: "go_test.txt",
        tool: "shell",
        input: || json!({"cmd": ["bash", "-lc", "go test -v ./..."]}),
        keep: &[
            "limiter_test.go:361: tokens 140 exceed cap 100 after refill(50)",
            "--- FAIL: TestRefillCaps/refill#02 (0.00s)",
            "FAIL\texample.com/ratelimit",
        ],
        filter: "test-output",
    },
    Fixture {
        file: "cargo_build.txt",
        tool: "Bash",
        input: || json!({"command": "cargo build --color always"}),
        keep: &[
            "warning: unused variable: `unused`",
            "--> src/lib.rs:10:9",
            "let unused = 5;",
            "Finished `dev` profile",
        ],
        filter: "build-log",
    },
    Fixture {
        file: "npm_install.txt",
        tool: "run_terminal_cmd",
        input: || json!({"command": "npm install express@4 typescript vitest@1 eslint@8 --loglevel=http"}),
        keep: &["npm warn deprecated eslint@8.57.1", "added 239 packages in 11s"],
        filter: "build-log",
    },
    Fixture {
        file: "git_diff.txt",
        tool: "Bash",
        input: || json!({"command": "git diff HEAD"}),
        keep: &[
            "diff --git a/crates/hub-ir/src/lib.rs b/crates/hub-ir/src/lib.rs",
            "+        let r = HubRequest {",
            "diff --git a/crates/hub-translate/tests/streaming.rs b/crates/hub-translate/tests/streaming.rs",
        ],
        filter: "git-diff",
    },
    Fixture {
        file: "git_status.txt",
        tool: "Bash",
        input: || json!({"command": "git status"}),
        keep: &[
            "On branch main",
            "D  crates/cli/src/main.rs",
            "M  crates/hub-router/src/lib.rs",
            " M crates/hub-translate/src/openai.rs",
            "?? NOTES.md",
            "?? scratch/",
        ],
        filter: "git-status",
    },
    Fixture {
        file: "git_log.txt",
        tool: "Bash",
        input: || json!({"command": "git log"}),
        keep: &[
            "chore(release): v0.1.0-alpha.1",
            "fix(router): do not cool down accounts on 400 errors",
            "chore: import workspace skeleton",
            "Minh Nguyen",
        ],
        filter: "git-log",
    },
    Fixture {
        file: "ls_r.txt",
        tool: "Bash",
        input: || json!({"command": "ls -R ."}),
        keep: &["./src/routes:", "users.ts", "./node_modules: [squeeze:", "package.json"],
        filter: "listing",
    },
    Fixture {
        file: "rg.txt",
        tool: "Grep",
        input: || json!({"pattern": "fn |impl ", "path": "src", "output_mode": "content"}),
        keep: &["src/lib.rs:65:", "more matches in src/ser.rs", "[squeeze: showing"],
        filter: "grep",
    },
];

fn request_for(tool: &str, input: Value, result: &str) -> ChatRequest {
    ChatRequest {
        model: "hub/balanced".into(),
        messages: vec![
            Message::user_text("please run it"),
            Message {
                role: Role::Assistant,
                content: vec![ContentPart::tool_use("toolu_1", tool, input)],
            },
            Message {
                role: Role::User,
                content: vec![ContentPart::tool_result(
                    "toolu_1",
                    vec![ContentPart::text(result)],
                    false,
                )],
            },
        ],
        ..Default::default()
    }
}

fn result_text(req: &ChatRequest) -> String {
    req.messages[2].content[0].plain_text()
}

fn strip_ansi_for_check(s: &str) -> String {
    hub_squeeze::normalize::strip_ansi(s).into_owned()
}

#[test]
fn each_fixture_keeps_key_info_and_saves() {
    let cfg = SqueezeConfig::default();
    for fx in FIXTURES {
        let original = load(fx.file);
        let mut req = request_for(fx.tool, (fx.input)(), &original);
        let stats = squeeze_request(&mut req, &cfg);
        let out = result_text(&req);
        assert!(out.len() < original.len(), "{}: not shorter", fx.file);
        assert!(
            stats.filters.iter().any(|f| f == fx.filter),
            "{}: filters {:?}",
            fx.file,
            stats.filters
        );
        for k in fx.keep {
            assert!(out.contains(k), "{}: lost {k:?}\n---\n{out}", fx.file);
            // Rewriting filters change the line format; the others keep lines verbatim.
            if !matches!(fx.filter, "git-status" | "git-log")
                && !k.contains("squeeze")
                && !k.contains("more matches")
            {
                assert!(
                    strip_ansi_for_check(&original).contains(k),
                    "{}: bad expectation {k:?}",
                    fx.file
                );
            }
        }
        assert!(
            out.chars().count() <= cfg.max_chars,
            "{}: over max_chars",
            fx.file
        );
        assert_eq!(stats.results_seen, 1);
        assert_eq!(stats.results_squeezed, 1);
        assert_eq!(stats.chars_before, original.chars().count() as u64);
        assert_eq!(stats.chars_after, out.chars().count() as u64);
        assert_eq!(
            stats.est_tokens_saved,
            (stats.chars_before - stats.chars_after) / 4
        );
    }
}

#[test]
fn passing_tests_are_dropped_with_marker() {
    let out = squeeze_text(&load("cargo_test.txt"), Some("cargo test"), 24_000).text;
    assert!(!out.contains("test tests::add_case_001 ... ok"));
    // One marker per test binary.
    assert!(
        out.contains("running 108 tests\n[squeeze: 105 passing tests omitted]"),
        "{out}"
    );
    assert!(
        out.contains("running 30 tests\n[squeeze: 30 passing tests omitted]"),
        "{out}"
    );
    let out = squeeze_text(&load("pytest.txt"), Some("pytest -v"), 24_000).text;
    assert!(
        out.contains("[squeeze: 100 passing tests omitted]"),
        "{out}"
    );
    assert!(!out.contains("PASSED"));
}

#[test]
fn diff_over_budget_summarizes_files() {
    let original = load("git_diff.txt");
    let out = squeeze_text(&original, Some("git diff HEAD"), 24_000).text;
    // Every file header survives, either in full or as a summary line.
    let files = original
        .lines()
        .filter(|l| l.starts_with("diff --git "))
        .count();
    let kept = out.lines().filter(|l| l.starts_with("diff --git ")).count();
    assert_eq!(files, kept);
    // A tight budget forces per-file "+N −M" summaries.
    let tight = squeeze_text(&original, Some("git diff HEAD"), 6_000).text;
    assert!(tight.contains(" omitted]"), "{tight}");
    assert!(tight.contains('−'));
    assert!(tight.chars().count() <= 6_000);
}

#[test]
fn fixtures_are_idempotent() {
    let cfg = SqueezeConfig::default();
    for fx in FIXTURES {
        let original = load(fx.file);
        let mut req = request_for(fx.tool, (fx.input)(), &original);
        squeeze_request(&mut req, &cfg);
        let once = req.clone();
        let stats = squeeze_request(&mut req, &cfg);
        assert_eq!(req, once, "{} not idempotent", fx.file);
        assert_eq!(stats.results_squeezed, 0, "{}", fx.file);
        assert_eq!(stats.chars_before, stats.chars_after);
    }
}

#[test]
fn fixtures_with_small_max_chars_are_idempotent_and_bounded() {
    for fx in FIXTURES {
        let original = load(fx.file);
        for max in [500, 2_000, 8_000] {
            let once = squeeze_text(&original, Some("x"), max).text;
            let twice = squeeze_text(&once, Some("x"), max).text;
            assert_eq!(once, twice, "{} @ {max}", fx.file);
            assert!(once.chars().count() <= max, "{} @ {max}", fx.file);
        }
    }
}

#[test]
fn read_tool_results_untouched_byte_for_byte() {
    let cfg = SqueezeConfig {
        min_chars: 0,
        ..Default::default()
    };
    // Noisy content that every filter would love to touch.
    let content = format!(
        "{}\n\u{1b}[31mred\u{1b}[0m   \r\n\n\n\n\nsame\nsame\nsame\ntrailing   \n",
        load("cargo_test.txt")
    );
    for (tool, input) in [
        ("Read", json!({"file_path": "/x/src/lib.rs"})),
        ("read_file", json!({"path": "src/lib.rs"})),
        ("VIEW", json!({"path": "src/lib.rs"})),
        ("view_file", json!({"path": "src/lib.rs"})),
        ("open_file", json!({"path": "src/lib.rs"})),
        ("cat_file", json!({"path": "src/lib.rs"})),
        ("NotebookRead", json!({"notebook_path": "a.ipynb"})),
        ("readFile", json!({"path": "src/lib.rs"})),
        ("mcp__filesystem__read_file", json!({"path": "src/lib.rs"})),
        ("Bash", json!({"command": "cat src/lib.rs"})),
        (
            "shell",
            json!({"cmd": ["bash", "-lc", "sed -n '1,400p' src/lib.rs"]}),
        ),
        ("Bash", json!({"command": "cd crates && nl -ba src/lib.rs"})),
    ] {
        let mut req = request_for(tool, input, &content);
        let before = req.clone();
        let stats = squeeze_request(&mut req, &cfg);
        assert_eq!(req, before, "{tool} was modified");
        assert_eq!(stats.results_squeezed, 0);
        assert_eq!(stats.results_seen, 1);
    }
}

#[test]
fn custom_exempt_tools() {
    let cfg = SqueezeConfig {
        exempt_tools: vec!["MyFetch".into()],
        ..Default::default()
    };
    let content = load("cargo_test.txt");
    let mut req = request_for("myfetch", json!({"command": "cargo test"}), &content);
    let before = req.clone();
    squeeze_request(&mut req, &cfg);
    assert_eq!(req, before);
}

#[test]
fn short_errors_untouched_long_errors_squeezed() {
    let cfg = SqueezeConfig::default();
    let mk = |text: &str| {
        let mut req = request_for("Bash", json!({"command": "cargo test"}), text);
        if let ContentPart::ToolResult { is_error, .. } = &mut req.messages[2].content[0] {
            *is_error = true;
        }
        req
    };
    let short = "\u{1b}[31merror\u{1b}[0m   \n".repeat(150); // ~2.4k chars
    let mut req = mk(&short);
    let before = req.clone();
    squeeze_request(&mut req, &cfg);
    assert_eq!(req, before);

    let long = load("cargo_test.txt") + &load("pytest.txt");
    assert!(long.len() > 4000);
    let mut req = mk(&long);
    let stats = squeeze_request(&mut req, &cfg);
    assert_eq!(stats.results_squeezed, 1);
}

#[test]
fn images_and_unknown_tools_untouched() {
    let cfg = SqueezeConfig::default();
    let noisy = load("npm_install.txt");
    let image = ContentPart::image(ImageSource::Base64 {
        media_type: "image/png".into(),
        data: "AAAA".repeat(500),
    });
    let mut req = request_for("Bash", json!({"command": "npm install"}), &noisy);
    if let ContentPart::ToolResult { content, .. } = &mut req.messages[2].content[0] {
        content.push(image.clone());
    }
    squeeze_request(&mut req, &cfg);
    if let ContentPart::ToolResult { content, .. } = &req.messages[2].content[0] {
        assert_eq!(content[1], image);
        assert!(content[0].plain_text().len() < noisy.len());
    }

    // A result whose tool_use cannot be found is left alone.
    let mut req = request_for("Bash", json!({"command": "npm install"}), &noisy);
    if let ContentPart::ToolResult { tool_use_id, .. } = &mut req.messages[2].content[0] {
        *tool_use_id = "toolu_missing".into();
    }
    let before = req.clone();
    let stats = squeeze_request(&mut req, &cfg);
    assert_eq!(req, before);
    assert_eq!(stats.results_seen, 1);
}

#[test]
fn disabled_and_min_chars() {
    let noisy = load("npm_install.txt");
    let mut req = request_for("Bash", json!({"command": "npm install"}), &noisy);
    let before = req.clone();
    let stats = squeeze_request(
        &mut req,
        &SqueezeConfig {
            enabled: false,
            ..Default::default()
        },
    );
    assert_eq!(req, before);
    assert_eq!(stats, SqueezeStats::default());

    let cfg = SqueezeConfig {
        min_chars: 1_000_000,
        ..Default::default()
    };
    let stats = squeeze_request(&mut req, &cfg);
    assert_eq!(req, before);
    assert_eq!(stats.results_squeezed, 0);
    assert_eq!(stats.chars_before, stats.chars_after);
}

#[test]
fn multi_turn_conversation_stats() {
    let cfg = SqueezeConfig::default();
    let mut messages = vec![Message::user_text("fix the tests")];
    for (i, fx) in FIXTURES.iter().enumerate() {
        let id = format!("toolu_{i}");
        messages.push(Message {
            role: Role::Assistant,
            content: vec![
                ContentPart::text("running"),
                ContentPart::tool_use(id.clone(), fx.tool, (fx.input)()),
            ],
        });
        messages.push(Message {
            role: Role::User,
            content: vec![ContentPart::tool_result(
                id,
                vec![ContentPart::text(load(fx.file))],
                false,
            )],
        });
    }
    let mut req = ChatRequest {
        model: "m".into(),
        messages,
        ..Default::default()
    };
    let stats = squeeze_request(&mut req, &cfg);
    assert_eq!(stats.results_seen as usize, FIXTURES.len());
    assert_eq!(stats.results_squeezed as usize, FIXTURES.len());
    let mut names = stats.filters.clone();
    names.sort();
    names.dedup();
    assert_eq!(
        names.len(),
        stats.filters.len(),
        "filters must be deduplicated"
    );
    for f in [
        "normalize",
        "test-output",
        "build-log",
        "git-diff",
        "git-status",
        "git-log",
        "listing",
        "grep",
    ] {
        assert!(
            stats.filters.iter().any(|x| x == f),
            "missing {f}: {:?}",
            stats.filters
        );
    }
}

/// Aggregate savings over all fixtures. Target: ≥ 20%.
#[test]
fn aggregate_savings_report() {
    let cfg = SqueezeConfig::default();
    let mut before = 0u64;
    let mut after = 0u64;
    println!(
        "{:<18} {:>9} {:>9} {:>7}",
        "fixture", "before", "after", "saved"
    );
    for fx in FIXTURES {
        let original = load(fx.file);
        let mut req = request_for(fx.tool, (fx.input)(), &original);
        let s = squeeze_request(&mut req, &cfg);
        before += s.chars_before;
        after += s.chars_after;
        let pct = 100.0 * (s.chars_before - s.chars_after) as f64 / s.chars_before as f64;
        println!(
            "{:<18} {:>9} {:>9} {:>6.1}%",
            fx.file, s.chars_before, s.chars_after, pct
        );
    }
    let pct = 100.0 * (before - after) as f64 / before as f64;
    println!("{:<18} {:>9} {:>9} {:>6.1}%", "TOTAL", before, after, pct);
    assert!(pct >= 20.0, "aggregate savings {pct:.1}% < 20%");
}

// ------------------------------------------------- prompt caching
//
// Squeeze no longer skips the cached prefix. It is a deterministic function
// of each tool result, so the bytes we send for an old turn are the same on
// every later turn and the provider cache keeps matching.

/// user, assistant(Bash#1), user(result#1), assistant(Bash#2), user(result#2, text)
fn two_result_request() -> ChatRequest {
    let noisy = load("npm_install.txt");
    let call = |id: &str| Message {
        role: Role::Assistant,
        content: vec![ContentPart::tool_use(
            id,
            "Bash",
            json!({"command": "npm install"}),
        )],
    };
    let result = |id: &str| ContentPart::tool_result(id, vec![ContentPart::text(&noisy)], false);
    ChatRequest {
        model: "hub/balanced".into(),
        messages: vec![
            Message::user_text("install deps"),
            call("toolu_1"),
            Message {
                role: Role::User,
                content: vec![result("toolu_1")],
            },
            call("toolu_2"),
            Message {
                role: Role::User,
                content: vec![result("toolu_2"), ContentPart::text("go on")],
            },
        ],
        ..Default::default()
    }
}

fn ephemeral() -> Option<Value> {
    Some(json!({"type": "ephemeral"}))
}

fn squeezed(req: &ChatRequest, msg: usize) -> bool {
    req.messages[msg].content[0].plain_text().len() < load("npm_install.txt").len()
}

#[test]
fn no_cache_control_squeezes_everything() {
    let mut req = two_result_request();
    let stats = squeeze_request(&mut req, &SqueezeConfig::default());
    assert_eq!(stats.results_squeezed, 2);
    assert_eq!(stats.results_cache_protected, 0);
    assert!(squeezed(&req, 2) && squeezed(&req, 4));
}

#[test]
fn cache_breakpoints_do_not_stop_squeeze_and_are_kept() {
    // On the first result, on the trailing text of the newest turn (what
    // Claude Code does), and on an assistant tool_use between the results.
    for (m, p) in [(2usize, 0usize), (4, 1), (3, 0)] {
        let mut req = two_result_request();
        req.messages[m].content[p].set_cache_control(ephemeral());
        let stats = squeeze_request(&mut req, &SqueezeConfig::default());
        assert_eq!(stats.results_seen, 2, "breakpoint at {m}/{p}");
        assert_eq!(stats.results_squeezed, 2, "breakpoint at {m}/{p}");
        assert_eq!(stats.results_cache_protected, 0);
        assert!(squeezed(&req, 2) && squeezed(&req, 4));
        assert_eq!(
            req.messages[m].content[p].cache_control(),
            ephemeral().as_ref(),
            "cache_control must survive squeezing"
        );
    }
}

#[test]
fn squeeze_is_deterministic_across_calls() {
    let cfg = SqueezeConfig::default();
    let mut first = two_result_request();
    first.messages[4].content[1].set_cache_control(ephemeral());
    let stats = squeeze_request(&mut first, &cfg);
    let bytes = serde_json::to_vec(&first).expect("serialize");
    for _ in 0..20 {
        let mut again = two_result_request();
        again.messages[4].content[1].set_cache_control(ephemeral());
        assert_eq!(squeeze_request(&mut again, &cfg), stats);
        assert_eq!(serde_json::to_vec(&again).expect("serialize"), bytes);
    }
    // Squeezing already squeezed history is a no-op (idempotent).
    let mut twice = first.clone();
    squeeze_request(&mut twice, &cfg);
    assert_eq!(twice, first);
    const { assert!(hub_squeeze::SQUEEZE_VERSION >= 2) };
}

/// The next turn resends the same history plus new messages and moves the
/// breakpoint forward. The previously cached prefix must come out of Squeeze
/// byte for byte as it did on the earlier turn.
#[test]
fn cached_prefix_bytes_are_stable_from_turn_to_turn() {
    let cfg = SqueezeConfig::default();
    let mut turn1 = two_result_request();
    turn1.messages[4].content[1].set_cache_control(ephemeral());
    squeeze_request(&mut turn1, &cfg);

    let mut turn2 = two_result_request();
    // Claude Code moves the marker to the newest turn.
    turn2.messages.push(Message::assistant_text("done"));
    turn2.messages.push(Message {
        role: Role::User,
        content: vec![ContentPart::text("thanks").with_cache_control(ephemeral())],
    });
    turn2.messages[4].content[1].set_cache_control(ephemeral());
    squeeze_request(&mut turn2, &cfg);

    let prefix1 = serde_json::to_vec(&turn1.messages[..5]).expect("serialize");
    let prefix2 = serde_json::to_vec(&turn2.messages[..5]).expect("serialize");
    assert_eq!(prefix1, prefix2);
}

#[test]
fn system_and_tool_breakpoints_do_not_matter() {
    let mut req = two_result_request();
    req.system = vec![ContentPart::text("sys").with_cache_control(ephemeral())];
    req.tools = vec![hub_ir::Tool {
        cache_control: ephemeral(),
        ..hub_ir::Tool::new("Bash", None, json!({"type": "object"}))
    }];
    let stats = squeeze_request(&mut req, &SqueezeConfig::default());
    assert_eq!(stats.results_squeezed, 2);
    assert_eq!(stats.results_cache_protected, 0);
}
