# PM — 9aihub-mvp
**User:** developer using AI coding tools (Claude Code, Codex, Cursor, Cline, OpenCode) who juggles several providers/keys and wants zero downtime and lower cost.
## Stories (MVP)
1. As a dev, I run `9aihub connect claude-code` and my tool routes through the hub; `disconnect` restores my config.
2. As a dev, I add API keys for Anthropic/OpenAI/Gemini/OpenRouter (and Ollama local) and use any of their models from any client format.
3. As a dev, when a key hits 429/quota, the request silently falls back to the next candidate in my profile.
4. As a dev, I see per-request route reason, tokens, cost and Squeeze savings live in the desktop app.
5. As a dev, I set a daily $ budget per tier and the hub stops using a tier when exhausted.
## Success criteria
Install→first request < 2 min; added p99 < 5 ms; Squeeze ≥ 20% on agentic tool output with zero Read-tool modification; 0 panics on mocked fallback suite.
## Out of scope v0.1
Subscription/CLI Bridge, cheap-tier providers beyond registry stubs, Responses API, team mode, remote access.
