#!/usr/bin/env bash
# Real-key smoke test for ADR-018 (append-only history on Claude Opus 5.6 / Sonnet 5.6).
#
#   scripts/smoke-claude-5-6.sh                      # claude-opus-5-6
#   MODEL=claude-sonnet-5-6 scripts/smoke-claude-5-6.sh
#
# Needs a running hub (`9aihub`) with an Anthropic key (`9aihub add-key anthropic`), Squeeze and
# Secret Shield at their defaults, plus curl and jq. Sends 3 requests (a few cents). Each turn sends
# the previous answer back unchanged, thinking blocks included, with a fake `.env` password (Secret
# Shield masks it) and a long tool result (Squeeze shortens it). Pass: every turn prints HTTP 200 and
# `x-9aihub-route: anthropic/<MODEL>`. Fail: HTTP 400 "... bound to a different conversation".
# Env: HUB (default http://127.0.0.1:31391), HUB_KEY (default: from `9aihub key --show`), MODEL.
set -euo pipefail

HUB="${HUB:-http://127.0.0.1:31391}"
MODEL="${MODEL:-claude-opus-5-6}"
HUB_KEY="${HUB_KEY:-$(9aihub key --show | awk '/^API key/ {print $NF}')}"
hdr="$(mktemp)"
trap 'rm -f "$hdr"' EXIT

SYS='[{"type":"text","text":"You are a coding agent. Use the Bash tool to run commands."}]'
TOOLS='[{"name":"Bash","description":"Run a shell command","input_schema":{"type":"object","properties":{"command":{"type":"string"}},"required":["command"]}}]'
PW="Qm7vX2pL9""tR4zK8" # fake; never a real secret
MSGS="$(jq -n --arg pw "$PW" '[{role:"user",content:[{type:"text",
  text:("My .env:\nDB_PASSWORD=" + $pw + "\nRun the test suite with the Bash tool (cargo test), then tell me whether that password looks strong.")}]}]')"

call() {
  jq -n --arg model "$MODEL" --argjson s "$SYS" --argjson t "$TOOLS" --argjson m "$MSGS" \
    '{model:$model,max_tokens:8000,output_config:{effort:"high"},system:$s,tools:$t,messages:$m}' |
    curl -sS -D "$hdr" "$HUB/v1/messages" -H "x-api-key: $HUB_KEY" \
      -H "anthropic-version: 2023-06-01" -H "content-type: application/json" --data-binary @-
}

report() { # turn, body
  printf 'turn %s: %s | %s | ' "$1" "$(head -1 "$hdr" | tr -d '\r')" \
    "$(grep -i '^x-9aihub-route' "$hdr" | tr -d '\r' || echo 'no route header')"
  jq -c '{stop_reason, blocks: [.content[]?.type], error: .error.message}' <<<"$2"
}

OUT="$(for i in $(seq 1 300); do echo "test suite::case_$i ... ok"; done; echo "test result: ok. 300 passed; 0 failed")"
for turn in 1 2 3; do
  R="$(call)"
  report "$turn" "$R"
  CONTENT="$(jq '.content' <<<"$R")"
  [[ "$CONTENT" == "null" ]] && exit 1
  ID="$(jq -r '[.content[] | select(.type == "tool_use")][0].id // empty' <<<"$R")"
  if [[ -n "$ID" ]]; then
    NEXT="$(jq -n --arg id "$ID" --arg out "$OUT" '[{type:"tool_result",tool_use_id:$id,content:[{type:"text",text:$out}]}]')"
  else
    NEXT='[{"type":"text","text":"Thanks. Anything else to check?"}]'
  fi
  MSGS="$(jq -n --argjson m "$MSGS" --argjson a "$CONTENT" --argjson u "$NEXT" \
    '$m + [{role:"assistant",content:$a},{role:"user",content:$u}]')"
done
