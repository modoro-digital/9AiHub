# ADR-006: OpenAI Responses API endpoint (`/v1/responses`)

**Status:** Accepted · **Date:** 2026-12-21 · **Feature:** v0.2-codex-web
**Author:** 10x-Team (Architect + Staff Engineer)

## Context
Codex CLI talks only the OpenAI Responses API (`wire_api = "responses"`); chat-completions support in Codex is deprecated/removed. In v0.1, Codex is a "manual" client and effectively unusable through the hub. Codex is one of the top coding agents in the target audience.

## Decision
Add a third inbound wire format, `WireFormat::OpenaiResponses`, in `hub-translate`:
- Decode `POST /v1/responses` (input items: messages, `function_call`, `function_call_output`, reasoning items; `instructions`; tools of type `function`; `tool_choice`; `max_output_tokens`; `stream`) into the canonical IR.
- Encode IR results and stream events into Responses objects and SSE events (`response.created`, `response.output_item.added`, `response.output_text.delta`, `response.function_call_arguments.delta`, `response.output_item.done`, `response.completed`, `response.failed`).
- Stateless only: `store` is ignored, and `previous_response_id` gets a clear 400 error (Codex sends full input every turn).
- Built-in hosted tools (web_search, file_search, computer_use) are unsupported, so they are dropped with a warning header rather than failing.
- Upstream stays any provider: the router and executors are unchanged. Squeeze applies to `function_call_output`.
- Codex auto-connect: write `~/.codex/config.toml` `[model_providers.9aihub]` with `wire_api = "responses"`, `env_key`, and `model_provider`, using toml_edit with the existing sidecar restore. Codex becomes an "auto" client.

## Alternatives Considered
| Alternative | Pros | Cons | Why Not |
|---|---|---|---|
| Pass `/v1/responses` through only to OpenAI | Trivial | Codex locked to OpenAI; no fallback, no routing | Defeats the product |
| Stateful Responses (store + previous_response_id) | Full spec | Needs a conversation store holding prompt content | Privacy (ADR-005: metadata-only logs); Codex doesn't need it |
| Keep Codex manual | Zero work | Top client unusable | Major adoption gap |

## Consequences
- Positive: Codex works with every provider and with fallback. The third format proves the IR's generality.
- Negative: Responses is a large, moving spec, so we support the subset Codex and common SDKs use.
- Risks: Codex config keys drift. Mitigation: golden fixtures from the official docs, and a `doctor` check.
