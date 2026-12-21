# SDE: post-MVP UX additions (2026-12-21)

Built after the v0.1 MVP, on user request (reference screenshots: inspiration only, original design).

- **Chat screen**: model picker over the catalog and profiles, streaming via the proxy, markdown and code highlighting, conversations kept in IndexedDB, lazy-loaded.
- **Providers**: 22 declarative TOML providers, custom providers, sectioned grid.
- **Connect v2**: 14 clients (Claude Code, OpenCode, Qwen Code and Factory Droid are auto; Cline, Kilo, Roo, Continue, Zed, Crush, Goose, Aider, Codex and Cursor are manual). Per-client model mapping (`connect_with`, `--map`), preview, and a test panel. Gemini CLI and Amp skipped (no compatible endpoint).
- **Usage analytics**: migration v2 adds the `usage_hourly` rollup and triggers; `/api/stats?range=`, `/api/usage/breakdown`, `/api/topology` and an SSE `flow` event. The Overview has a live-flow topology; the new Usage page has charts, a breakdown table and CSV export. Queries take 8–23 ms on 100k rows.

Tests: 316 pass in the workspace. Clippy, fmt, desktop tsc, lint and build are clean.

Debt:
- Hourly buckets are in UTC.
- SavingsChart.tsx is unused.
- Droid/Qwen/Crush config shapes are verified against docs only.
- Mock flow events outnumber the logged requests.
- Test button uses chat/completions for Anthropic-protocol tools.
