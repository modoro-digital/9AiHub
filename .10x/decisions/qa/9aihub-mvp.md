# QA — 9aihub-mvp
Status 2026-12-21 (`3f13e37`): 206 tests pass; clippy, fmt, tsc, lint and build are clean. Verdict **ship-with-fixes**. Full detail: `.10x/reviews/2026-12-21-qa-report.md`.

Blocking bugs: Q1 Squeeze panic (`hub-squeeze/src/filters/git_log.rs:22`) + `panic="abort"` crashes the server. Q2 a truncated upstream stream is reported as `end_turn`. Q3 no TCP_NODELAY: +44 ms on every stream (fix proven: 0.39 ms p50).

## Quality gates (CI, every PR)
1. `cargo test --workspace`, `cargo clippy --all-targets -D warnings`, `cargo fmt --check`, `pnpm -C apps/desktop typecheck lint build`.
2. `cargo deny check` (advisories, bans, licenses).
3. Squeeze and translator fuzz/property tests with multibyte text at every byte offset; Squeeze must never panic (catch_unwind fallback).
4. Server integration tests with wiremock for: mid-stream EOF without a terminal event, error after Start, stream=true with a JSON reply, 429 Retry-After passthrough, single-account cooldown, client disconnect logging.
5. Latency benchmark against a local fast upstream: added p50 < 1 ms and p99 < 5 ms (1 concurrent), stream and non-stream.
6. SseParser: linear time (16 MiB in < 100 ms) and a bounded line length.

## Release gates (v0.1 tag)
Q1–Q3 fixed with regression tests; 10k mocked requests including fallback paths with 0 crashes (spec §11); idle RSS < 30 MB (measured 26.5 MB).
