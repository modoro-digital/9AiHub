# ADR-004: Tauri 2 desktop app embedding the server

**Status:** Accepted · **Date:** 2026-12-21 · **Feature:** 9aihub-mvp

## Decision
Desktop = Tauri 2 shell + React/TS/Tailwind UI. UI talks to the hub over its local admin HTTP API (`/api/*` + SSE `/api/events`), so the same UI can be served headless by the binary later. The Tauri app starts the server in-process (hub-server as a library).

## Alternatives Considered
| Alternative | Pros | Cons | Why Not |
|---|---|---|---|
| Electron | Mature | 100MB+, RAM | Contradicts "lean" |
| Tauri IPC commands only | Tighter | UI not reusable headless | HTTP API reuse wins |
| egui/iced native | Pure Rust | Less trendy UI, slower to iterate | UI quality matters |

## Consequences
+ One UI for desktop and headless. − Admin API must be protected (local token).
