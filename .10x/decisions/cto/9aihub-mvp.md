# CTO — 9aihub-mvp
- **Verdict:** Build. Lean Rust core, not a port of 9Router (185K LOC JS). Learn mechanisms only; no code copied.
- **Why:** Global OSS dev tool; win on UX (one-command connect, explainable routing, savings ledger), not on raw speed.
- **Stack:** Rust (tokio, axum, reqwest+rustls, serde, rusqlite bundled, keyring, clap, tracing). Desktop: Tauri 2 + React + TS + Tailwind.
- **License:** MIT (max adoption). **Default port:** 31391.
- **Compliance:** Never read/store/proxy subscription OAuth tokens. Tier 1 MVP = official API keys. Subscriptions later via CLI Bridge (official CLIs). No web-scraping providers, no MITM.
- **Approved by user** 2026-12-21 ("ok làm đi").
