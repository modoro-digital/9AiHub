# Senior Engineer — 9aihub-mvp
- Translate: Anthropic tool_result lives in user message content; OpenAI uses role=tool messages → IR keeps Anthropic shape (ToolResult part in user msg). Consecutive same-role merges on encode for Anthropic. Gemini: functionCall/functionResponse, ids synthesized.
- Streaming: decoder per upstream format emits IR StreamEvents; encoder per client format emits SSE frames. OpenAI chunk usage via stream_options.include_usage.
- Squeeze: map tool_use id → tool name; exempt read tools; detect command by tool input (`command` field) or content shape.
- Router: health keyed by account_id+model for 429 model-scoped, account-level for 401/403.
- Server: fallback loop buffers nothing; waits for upstream status/headers, and for SSE peeks first event before committing.
- Connect: always back up file to `<file>.9aihub.bak` before edit; disconnect restores or removes only our keys.
