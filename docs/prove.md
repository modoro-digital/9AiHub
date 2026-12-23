# Prove: find the cheapest model that can do your work

> **Coming in the next release.** This is on `main` but not in the v0.2.0 download yet.
> This first stage ships `scan` (free), `run --dry-run` (free) and the full runner, which is
> **off by default**: a real run needs an explicit budget, `--yes` and `[prove] allow_paid = true`.

Prove replays commits from **your own repository** on several models through the hub, grades each
attempt with the tests that shipped with the commit, and reports pass rate, cost and time per
model. Design record: [ADR-016](../.10x/adrs/016-prove.md).

```bash
9aihub prove scan                                   # find usable commits, verify them ($0, sends nothing)
9aihub prove tasks                                  # the saved task set and its prompts
9aihub prove drop 3f2a9c1                           # exclude a task whose commit message is a poor prompt
9aihub prove run --models openai/gpt-6.2-sol,deepseek/deepseek-flash --tasks 5 --dry-run
9aihub prove run --models … --tasks 5 --budget-usd 5 --yes   # real run (see "Paid runs")
9aihub prove report [--run ID] [--json]
```

## 1. `prove scan` — free

Walks `git log` (newest first, merges excluded; `--limit 200`, `--since 2026-06-01`) and keeps a
commit when it:

- has one parent and a message that describes the change (≥ 12 characters and 3 words; no
  `wip`, `fixup!`, revert, merge, bump or release commits, nor `chore:`/`ci:`/`build:`/`style:`);
- changes at least one **test** file *and* one **source** file;
- stays small: ≤ 20 changed code files and ≤ 800 changed code lines (`--max-files`, `--max-lines`).
  Lockfiles, vendored and generated files are ignored; docs and images are not counted;
- adds nothing that looks like a secret (AWS, GitHub, Slack, OpenAI, Anthropic, Google, Stripe
  keys, private-key blocks).

Then the **oracle check** runs, in a throwaway copy, for each candidate:

1. the commit itself must **pass** its tests twice;
2. the parent, with the commit's test files copied in, must **fail** twice.

Anything flaky, broken or already passing is dropped with the reason. Scan stops after
`--max-tasks` (10) verified tasks and saves them in the local database (schema v6). With fewer than
5 usable tasks it says so: Prove will not fall back to a weaker grade.

The **prompt** of a task is the commit message, nothing else (never the diff or test names). Read
them in the scan output or `9aihub prove tasks`, and `drop` the poor ones.

### Test command

Detected from the commit's tree, or set with `--test-cmd` / `[prove] test_cmd`:

| Files | Test command | Prepare (dependencies, network on) |
|---|---|---|
| `Cargo.toml` | `cargo test --quiet -p <crate>` for each crate with a changed test (whole workspace if none) | `cargo fetch --quiet` |
| `package.json` with a `test` script | `pnpm test` / `yarn test` / `npm test` (by lockfile) | `pnpm install --frozen-lockfile` / `yarn install --frozen-lockfile` / `npm ci` |
| `pyproject.toml`, `pytest.ini`, `setup.cfg`, `tox.ini`, `conftest.py` | `python -m pytest -q` | none (use `--prepare-cmd`, e.g. a venv install) |
| `go.mod` | `go test ./...` | `go mod download` |
| `Makefile` with `test:` | `make test` | none |

The prepare step is the only one with network access, so package managers can download
dependencies (into Prove's own caches, not yours). Tests, model commands and grading run offline.

## 2. Isolation

Every verification, attempt and grade runs in a **throwaway export**, never in your checkout:

- `git archive <sha> | tar -x` into `<data dir>/prove/work/`, then a fresh `git init` with one
  baseline commit. There is no `.git` from your repository, so later commits (the answer) cannot be
  read. Not a `git worktree`: a worktree shares `.git`.
- The baseline's git dir sits next to the copy, not inside it, and is never mounted into the
  sandbox, so nothing a model writes can configure the git that Prove runs on your machine.
- The environment is scrubbed: only `PATH`, locale, `HOME`/`TMPDIR` inside the throwaway dir and
  cache locations. Tokens in your shell (`GH_TOKEN`, `AWS_*`, `ANTHROPIC_API_KEY`, …) are not
  passed.
- Each command has a time limit (600 s, `[prove] timeout_secs`; the whole process group is killed)
  and an output cap (256 KiB, head and tail kept).
- Copies are removed when the step ends, also on errors and panics; leftovers of a crash are swept
  after 6 h.

Sandbox backends (`--sandbox`, `[prove] sandbox`, default `auto` = first available):

| Backend | Where | Network | Home dir and secrets (`~/.ssh`, `~/.aws`, `~/.claude`, `~/.codex`) |
|---|---|---|---|
| `docker` | macOS, Linux, Windows (Docker Desktop / Engine) | `--network none` | not mounted |
| `bwrap` | Linux with bubblewrap | none (new network namespace) | hidden (tmpfs over `/home`, `/root`, `/tmp`) |
| `local` | anywhere | **not isolated** | `HOME` redirected, but absolute paths stay readable |

The docker image must contain the repo's toolchain: set `[prove] image = "rust:1.85"` (default by
language: `rust:1-slim`, `node:22-slim`, `python:3.12-slim`, `golang:1-bookworm`). `scan` runs only
your own code and tests (what `cargo test` would do anyway), so it may use `local`; `run` executes
model-written commands and refuses `local` unless you pass `--unsafe-local`.

## 3. How an attempt works

The built-in harness **`9aihub-mini/1`** gives every model the same system prompt, the commit
message as the task, and five tools: `list_files`, `read_file`, `write_file`, `run_command` and
`finish`. The loop runs inside the `9aihub` process and calls your hub at
`http://127.0.0.1:<port>/v1/chat/completions`, like any local client. Only the tools touch the
throwaway copy, and `run_command` executes in the sandbox **with no network**. So the sandbox never
needs to reach the hub, and the hub stays bound to `127.0.0.1` (see ADR-016 §5 for the options that
were rejected).

- **Pinned model**: requests send `provider/model`. Profiles (`hub/…`), combos and names that are
  not in the catalog are refused. After each attempt Prove reads the hub's request ledger; if a
  call was served by another model, or calls are missing, the attempt is `invalid`.
- **Temporary hub key** per run (`prove-<run>`): model allowlist = the run's models, daily and
  monthly USD limit = the budget, 24 h expiry, revoked when the run ends. The hub enforces it.
- **Per-attempt cap** (`--attempt-usd`, default 2 × budget / attempts) priced from each response's
  usage; also a 40-turn cap and a 20-minute limit.

### Grading

A **fresh** export of the parent; the attempt's patch is applied with `git apply`; the commit's test
files are copied over (deleted ones removed); the test command runs offline. Outcomes:

| Outcome | Meaning | Counts in pass rate |
|---|---|---|
| `pass` / `fail` | tests passed / failed (or the patch did not apply) | yes |
| `timeout` | the attempt or the tests ran out of time | yes |
| `over_budget` | the attempt cap or the run's hub-key limit was reached | yes |
| `infra_error` | hub 429 not caused by the key, 5xx, connection error; retried once | no, shown separately |
| `invalid` | another model served a call, or ledger rows are missing | no, shown separately |

Patches are kept in `<data dir>/prove/runs/<run>/<attempt>.patch` (mode 0600) so you can read what
each model wrote. They never leave your machine.

## 4. Paid runs

`run --dry-run` prints the plan (tasks × models), token and USD estimates from the catalog prices,
the providers that will receive your code, and everything a real run would still need. It sends
nothing.

A real run starts only when **all** of these hold, and lists every one that does not:

1. `[prove] allow_paid = true` in `config.toml` (default `false`);
2. `--budget-usd <USD>` (alias `--max-usd`), the hard cap of the run's hub key;
3. `--yes`;
4. a `docker` or `bwrap` sandbox, or `--unsafe-local`;
5. at least 5 saved, not dropped tasks (`--tasks` ≥ 5);
6. the hub is running (`9aihub serve`).

The estimate is per attempt `input = 12 × (4 000 + 3 × touched_tokens)` and
`output = 4 500 + 2 × diff_tokens` (touched tokens ≈ bytes of the files the commit touched ÷ 4,
diff tokens ≈ changed lines × 12), priced without cache discounts.

**Your code goes to every model you list.** Free tiers of some providers may use prompts for
training; the plan marks free-tier models, and you must name them explicitly.

## 5. Report

```
9aihub prove report            # latest run
9aihub prove report --run 0193… --json
```

Per model: passes / valid attempts with a 95 % Wilson interval, cost per attempt, cost per pass,
median time and excluded attempts. With fewer than 10 valid tasks, or overlapping intervals, the
report says **directional only** and declares no winner; it also names the cheapest model per pass
among those not distinguishable from the best. Losing results are always shown. Public repositories
may be in the models' training data, which inflates scores.

## Configuration

```toml
[prove]
allow_paid = false      # real runs are refused until this is true
sandbox = "auto"        # auto | docker | bwrap | local
# image = "rust:1.85"   # docker image with your toolchain
# test_cmd = "cargo test -p mycrate"
# prepare_cmd = "npm ci"
timeout_secs = 600      # per command
output_limit = 262144   # bytes of output kept per command
```

## Not in this stage

- External harnesses (Claude Code, OpenCode) and a container-to-hub path for them.
- `prove apply` (write the result as a combo) and the share card (`--card out.svg`).
- A dashboard page.
- Parallel attempts; disk quotas for the sandbox.
