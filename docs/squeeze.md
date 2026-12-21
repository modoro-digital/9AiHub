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
- **Tool results inside the prompt cache.** If the request carries Anthropic `cache_control`
  breakpoints, every tool result at or before the last breakpoint in the conversation is left
  byte-for-byte as sent (breakpoints on `tools` or `system` come before all messages, so they
  protect nothing). That prefix is what the provider has cached; changing it would turn a cheap
  cache read into a full-price cache write, which costs far more than squeezing saves. Requests
  without any `cache_control` are squeezed as before. Clients like Claude Code mark their newest
  user turn, so on that path Squeeze mostly leaves results alone and prompt caching does the
  saving; skipped results are counted in `SqueezeStats::results_cache_protected`.

And: **the output is never longer than the input.**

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
