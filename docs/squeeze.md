# Squeeze

Squeeze (`crates/hub-squeeze`) compresses **tool results** inside a request before it is sent
upstream. Coding agents run shell commands and paste the raw output back into the conversation, and
that output stays in context for every later turn. Most of it is noise: passing tests, progress bars,
`node_modules` listings, unchanged diff context.

Squeeze is a set of pure functions with golden-file tests. It runs on every request when
`[squeeze] enabled = true` (the default).

## What gets compressed

Each tool-result text goes through one pipeline, repeated until nothing changes, so the result is
idempotent:

```
normalize → one shape filter → dedupe → truncate
```

| Stage | What it does |
|---|---|
| `normalize` | Strips ANSI escape codes, keeps only the final state of `\r` progress redraws, trims trailing whitespace, collapses long runs of blank lines. |
| `test-output` | cargo test / nextest, pytest, jest / vitest / mocha, go test: drops passing-test lines, keeps failures, panics, assertion diffs and summaries, and adds one `[squeeze: N passing tests omitted]` marker. |
| `build-log` | Compilers and package managers: drops `Compiling …`/download/progress lines, keeps warnings and errors with their context, and collapses identical diagnostics as `(×N)`. |
| `git-diff` | Keeps file and hunk headers and changed lines, trims unchanged context to one line around each change; if still over budget, whole files are replaced by a `+N −M` summary. |
| `git-status` | Long-form status becomes porcelain-style lines; `(use "git add …")` hints are dropped. |
| `git-log` | One line per commit: short hash, refs, subject, author, date. E-mails, `Merge:` lines and bodies are dropped. |
| `listing` | `find`, `ls -R`, `tree`, `ls -la`: generated/vendored dirs (`node_modules`, `.git`, `target`, `dist`, …) become a count; very large listings keep the first few entries per directory plus `… N more`. |
| `grep` | `rg` / `grep -n` output: caps matching lines per file. |
| `dedupe` | Collapses runs of 3+ identical lines (digits ignored, so timestamps don't defeat it) into one line plus `[×N]`. |
| `truncate` | Hard cap at `max_chars` (default 24,000): keeps head and tail with a marker in between. |

The filter is picked from the shell command behind the tool call (`command`, `cmd` or `script` in
the tool input, including `["bash", "-lc", "…"]` argv arrays), or by sniffing the content when there
is no command.

## What is never touched

These rules hold no matter what is configured:

- **File-read tools.** `Read`, `read_file`, `view`, `view_file`, `open_file`, `NotebookRead` and
  MCP tools whose names contain `read_file`, `read_text_file`, `get_file_contents`, … Agents edit
  files by matching text byte for byte; changing what they read would break their next Edit.
- **Shell commands that print file contents:** `cat`, `bat`, `head`, `tail`, `nl`, `less`, `more`,
  `sed` (unless `sed -i`), `awk`, `xxd`, `hexdump`, `od`, PowerShell `Get-Content`/`gc`/`type`,
  and `git show REV:path`. Leading `cd x &&`, env assignments, `sudo` and `time` are looked through.
- **Error results shorter than 4,000 characters.** Short errors are exactly what the model needs to
  see. Long error dumps are compressed like any other output.
- **Results shorter than `min_chars`** (default 400).
- **Tool results whose originating tool call can't be found** in the request. They might be file
  reads.
- **Images** and other non-text content.
- **Anything in `exempt_tools`.**
And: **the output is never longer than the input.**

## Prompt caching

Squeeze works on every eligible tool result in the conversation, including the ones inside the
provider's cached prompt prefix (at or before an Anthropic `cache_control` breakpoint). The
`cache_control` markers themselves are passed through untouched.

This does not break caching. The provider caches the exact bytes 9AIHub sends, and the squeezed form
of a tool result is a pure, deterministic function of:

- the tool result's text,
- the command (or tool name) that produced it,
- the `[squeeze]` settings, and
- the Squeeze version (`hub_squeeze::SQUEEZE_VERSION`).

Clients resend the same history every turn, so 9AIHub sends the same squeezed bytes every turn and
the cached prefix keeps matching. The cache simply holds the smaller, squeezed prefix, so every
cache read is cheaper too.

**One-time cache miss.** Changing the `[squeeze]` settings (including turning Squeeze on or off) or
upgrading to a 9AIHub release with a different `SQUEEZE_VERSION` changes the bytes of old turns.
The next request in a running session then pays for one cache write instead of a cache read; after
that, hits resume. Squeeze never changes its output based on anything else (time, account, other
messages).

Earlier versions (before `SQUEEZE_VERSION` 2) skipped tool results inside the cached prefix. Clients
like Claude Code mark their newest turn on every request, so that rule left almost nothing to
squeeze. `SqueezeStats::results_cache_protected` is kept for compatibility and is always 0.

**Append-only history (Claude Opus 5.6, Sonnet 5.6, ADR-018).** These models bind each thinking
block to the exact conversation before it and answer `400 ... bound to a different conversation`
when an earlier turn changed. Because Squeeze re-squeezes the whole history the same way every
turn, earlier turns reach the provider byte for byte unchanged, so the check passes. Squeezing only
the newest turn would be the bug here: the newest result would be sent squeezed once and raw on
the next turn. Changing `[squeeze]` settings, or upgrading to a different `SQUEEZE_VERSION`, in the
middle of a conversation does change old turns once: on these models that conversation then
fails; start a new one.

## Robustness

Squeeze reads content that the agent fetched from anywhere (repositories, web pages), so it must
never take the router down. Every filter works on character boundaries, and a property test feeds
thousands of generated tool outputs mixed with CJK, emoji, combining marks and ANSI escapes through
every filter (`cargo test -p hub-squeeze --test fuzz`). As a second line of defence, each tool
result is squeezed inside `catch_unwind`: if a filter ever panics, that result is sent unchanged and
`panic-guard` appears in the request's filter list. Release builds use `panic = "unwind"` so this
works.

## Numbers, honestly

`cargo test -p hub-squeeze --test fixtures aggregate_savings_report -- --nocapture` prints the
savings on our 10 recorded real-world tool outputs (character counts):

| Fixture | Before | After | Saved |
|---|---:|---:|---:|
| cargo test | 6,429 | 2,017 | 68.6% |
| pytest | 10,529 | 2,537 | 75.9% |
| go test | 2,979 | 344 | 88.5% |
| cargo build | 1,309 | 469 | 64.2% |
| npm install | 79,090 | 986 | 98.8% |
| git diff | 26,123 | 17,758 | 32.0% |
| git status | 1,499 | 939 | 37.4% |
| git log | 5,049 | 1,978 | 60.8% |
| ls -R | 67,486 | 277 | 99.6% |
| rg | 92,963 | 23,826 | 74.4% |
| **Total** | **293,456** | **51,131** | **82.6%** |

These are **fixture results**, chosen because they are the noisy outputs Squeeze is built for.
A real agent session also contains system prompts, your code, file reads (never compressed) and
short outputs below `min_chars`. So savings on a whole session are much lower. **The design target is
roughly 20 to 40% fewer input tokens on tool-heavy sessions; that range has not been measured yet.**
A reproducible session benchmark is on the roadmap. Contributions welcome.

The ledger records saved tokens (estimated as saved characters ÷ 4) and their approximate dollar
value for each request.

## Configuration

```toml
[squeeze]
enabled = true          # turn Squeeze off entirely
min_chars = 400         # leave tool results shorter than this alone
max_chars = 24000       # hard cap per tool result after filtering
exempt_tools = ["my_mcp_reader"]   # extra tool names never to touch (case-insensitive)
```

## Adding a filter

Filters live in `crates/hub-squeeze/src/filters/`. Each one is a `&str -> String` function that
returns its input unchanged when it doesn't apply and is idempotent. Add a recorded fixture to
`crates/hub-squeeze/tests/fixtures/` and a case in `tests/fixtures.rs` asserting that the key
information survives (failures, file names, error lines). The property tests in `tests/properties.rs`
check never-longer and idempotence for you.
