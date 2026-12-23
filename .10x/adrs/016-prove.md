# ADR-016: Prove — replay your own commits to find the cheapest model that can do your work

**Status:** Accepted (stage 1: scan, isolation, runner/grader scaffolding, report; no paid runs)
**Date:** 2026-12-23 · **Feature:** prove
**Author:** 10x-Team (Architect + Security + SDE + QA)
**Builds on:** ADR-005 (privacy), ADR-008 (hub keys, limits, ledger), ADR-010 (server mode),
ADR-012 (combos), ADR-013 (catalog prices), ADR-015 (guard, shield)
**Spec:** `specs/2026-12-23-prove-design.md` (project files)

## Context
Users pay frontier prices for work that cheaper models could do, but public benchmarks say little
about *their* code. Prove replays the user's own past commits on several models through the hub,
grades every attempt with the tests that shipped with the commit, and reports pass rate, cost and
time per model.

Forces:
- The agent writes and runs code. It must not reach the user's real working tree, their home-dir
  secrets (`~/.ssh`, `~/.aws`, `~/.claude`, `~/.codex`, cloud tokens in the environment) or the
  network, and it must not read the answer from git history.
- The hub binds `127.0.0.1` and classifies requests as local/public (ADR-008, ADR-010). Prove must
  not open the hub to the LAN or to other containers, and must not create a new "local" path.
- Every model gets the same harness, pinned to one `provider/model`, with a hard USD cap.
- No money is spent until the owner opts in three times: a config flag, a budget, and `--yes`.
- Must work on macOS and Linux (Windows best effort).

## Decision

### 1. Commands
```
9aihub prove scan   [--repo PATH] [--limit 200] [--since DATE] [--max-tasks 10] [--test-cmd CMD]
                    [--prepare-cmd CMD] [--sandbox auto|docker|bwrap|local] [--json]
9aihub prove tasks  [--repo PATH] [--json]          # list the saved task set and its prompts
9aihub prove drop   <task-id>                        # exclude a task with a poor prompt
9aihub prove run    --models p/m,p/m --tasks N --budget-usd X [--attempt-usd Y]
                    [--dry-run] [--yes] [--unsafe-local] [--json]
9aihub prove report [--run ID] [--json]
```
`--max-usd` is accepted as an alias of `--budget-usd` (the spec's name).

### 2. Task selection (`scan`, spends $0, sends nothing anywhere)
Walk `git log --no-merges` (newest first, `--limit` commits, optional `--since`). A commit is a
candidate when **all** hold:
- exactly one parent (no merges, no root commit);
- it changes at least one **test** file and at least one **source** file (by path: `tests/`,
  `test/`, `__tests__/`, `spec/`, `*_test.go`, `test_*.py`, `*_test.py`, `*.test.ts|js`,
  `*.spec.ts|js`, `*_tests.rs`, `tests.rs`; source = known code extensions that are not tests);
- it is not only lockfiles, docs, vendored (`vendor/`, `third_party/`, `node_modules/`) or
  generated (`dist/`, `build/`, `*.min.js`, `*.pb.go`, `*_generated.*`, `*.snap`) files — those
  paths are ignored when counting;
- size: ≤ 20 changed code files (source + tests) and ≤ 800 changed code lines (`--max-files`,
  `--max-lines`); docs, config and images are part of the commit but not counted; binary *code*
  files disqualify;
- the message describes the change: subject ≥ 12 characters and ≥ 3 words, not `wip`/`fixup!`/
  `squash!`/`revert`/`merge`/`bump`/`release` style, and not a conventional-commit
  `chore:`/`ci:`/`build:`/`style:` maintenance commit;
- the diff contains no secret-looking strings (AWS/GitHub/Slack/OpenAI/Anthropic/Google key
  shapes, private-key blocks). Such commits are never offered as tasks.

**Oracle check.** Each candidate is exported twice (§4): the parent with the commit's test files
applied, and the commit itself. Each side runs the test command twice. The parent side must fail
both times, the commit side must pass both times; anything else (flaky, commit does not build,
timeout) drops the commit and the reason is shown. A parent that fails to *compile* because the
new tests call code that does not exist yet counts as failing — that is the usual shape of a
feature commit.

**Test command detection** (first match in the commit's tree; `--test-cmd` or `[prove] test_cmd`
override): `Cargo.toml` → `cargo test` scoped with `-p <crate>` for every crate that owns a changed
test file (whole workspace if none resolves); `package.json` with a `test` script → `pnpm test` /
`yarn test` / `npm test` by lockfile; `pyproject.toml`/`pytest.ini`/`setup.cfg`/`tox.ini`/`conftest.py`
→ `python -m pytest -q`; `go.mod` → `go test ./...`; `Makefile` with a `test:` target →
`make test`. A matching **prepare command** fetches dependencies: `cargo fetch`, `pnpm install
--frozen-lockfile` / `yarn install --frozen-lockfile` / `npm ci`, `go mod download`; none for Python
(override with `--prepare-cmd`, e.g. a venv install).

Fewer than 5 usable tasks: scan says so and `run` refuses (no silent fallback to a weaker grade).

**Prompt** = the full commit message. Never the diff, never test names. The prompt is not stored:
it is re-read from git when needed and printed by `scan` and `prove tasks` so the user can `drop`
poor ones.

### 3. Persistence: SQLite schema v6
Three tables in the existing store (one file, one backup story, same migration machinery):
- `prove_tasks(id, repo, commit_sha, parent_sha, subject_len, files, lines, test_files (JSON paths),
  test_cmd, prepare_cmd, verified_at_ms, dropped)` — unique on `(repo, commit_sha)`.
- `prove_runs(id, repo, created_at_ms, finished_at_ms, models (JSON), tasks, budget_usd,
  attempt_usd, key_id, harness, sandbox, status, dry_run)`.
- `prove_attempts(id, run_id, task_id, model, outcome, input_tokens, output_tokens, cost_usd,
  duration_ms, turns, requests, invalid_reason, created_at_ms)`.

Only metadata goes into SQLite (ADR-005): SHAs, paths, counts, outcomes. Patches produced by an
attempt are saved as files (`<data_dir>/prove/runs/<run>/<attempt>.patch`, 0600) so the user can
inspect what a model wrote; they never leave the machine.

### 4. Isolation layer
A `Sandbox` trait (`name()`, `isolates_network()`, `isolates_home()`, `run(dir, cmd, opts)`) with
three backends, picked by `--sandbox` / `[prove] sandbox` (default `auto` = first available of
docker → bwrap → local):
| Backend | How | Network | Home dir / secrets |
|---|---|---|---|
| `docker` | `docker run --rm --network none --cap-drop ALL --security-opt no-new-privileges --pids-limit 512 --memory 4g --user <uid>:<gid> -v <task>:/work -v <cache>:/cache -w /work <image> sh -c <cmd>`; image from `[prove] image` or by language | none (prepare: default bridge) | not mounted |
| `bwrap` (Linux) | bubblewrap: read-only `/`, tmpfs over `/home`, `/root`, `/tmp`; task dir and cache bound read-write; only the toolchain dirs (`RUSTUP_HOME`, `~/.cargo/bin`, …) re-bound read-only; `--unshare-net --unshare-pid --die-with-parent --new-session` | none (prepare: shared) | hidden |
| `local` | plain child process | **not isolated** | `HOME` points into the throwaway dir, but absolute paths stay readable |

Common to all backends:
- **Throwaway copy, no history.** Never `git worktree` (it shares `.git`, so later commits — the
  answer — would be readable). The tree is exported with `git archive <sha> | tar -xm` into a
  fresh dir under `<data_dir>/prove/work/`, then `git init` + one baseline commit (fixed
  author, `.gitignore` honoured) so the attempt's diff is `git diff` against it. `tar -m` gives
  files a fresh mtime so build caches cannot mistake one export for another.
- **The baseline's git dir is outside the sandboxed tree.** A workspace is `<ws>/src` (code),
  `<ws>/home`, `<ws>/tmp` (mounted into the sandbox) and `<ws>/meta.git` (never mounted). Host-side
  git (`add`, `diff`, `apply`) uses `--git-dir <ws>/meta.git --work-tree <ws>/src` with global and
  system config off, `core.hooksPath=/dev/null` and `core.fsmonitor=false`. Otherwise a model could
  write `.git/config` (`core.fsmonitor`, filters) from inside the sandbox and the host's git would
  execute it.
- **Overlay without symlink tricks.** Grading removes whatever sits at a test path (a model may have
  planted a symlink) before writing the commit's file, and refuses parents that resolve outside.
- **Stable paths.** Scan, agent and grading each reuse one workspace path per data dir
  (`ws-slot-oracle|agent|grade`, guarded by a lock file; a busy slot falls back to a random dir).
  Cargo keys artifacts of path packages by path, so a stable path keeps the shared target dir from
  growing by gigabytes per export.
- **Environment scrubbed.** `env_clear()` then only `PATH`, `LANG`, `TERM=dumb`, `CI=1`,
  `HOME`/`TMPDIR` inside the throwaway dir, `CARGO_HOME`/`CARGO_TARGET_DIR`/`npm_config_cache`/
  `GOPATH`/`GOCACHE`/`PIP_CACHE_DIR` under a Prove cache, and `RUSTUP_HOME`. Tokens in the
  user's environment (`GH_TOKEN`, `AWS_*`, `ANTHROPIC_API_KEY`, …) never reach a command.
  The prepare step additionally gets the proxy and CA-bundle variables, because it is the only
  step allowed to use the network.
- **Limits.** Wall-clock timeout per command (default 600 s; the whole process group is killed),
  stdout+stderr capped (default 256 KiB, head and tail kept), and `--pids-limit`/`--memory` in
  docker. Disk use is not capped in stage 1 (documented).
- **Cleanup always.** Every workspace is a `TempDir` owned by an RAII guard (dropped on success,
  error and panic); `scan`/`run` also delete stale `prove/work/*` dirs older than 6 h left by a
  crash or `kill -9`.
- **Two caches.** `prove/cache/oracle` (scan and grading) and `prove/cache/agent` (commands the
  model runs). Grading compiles the commit's tests; keeping that cache away from the agent stops a
  later attempt from finding compiled test binaries of the answer.
- **`run` needs real isolation.** `docker` or `bwrap`; with only `local` available, `run` refuses
  unless `--unsafe-local` is given (and says what it does not protect). `scan` runs only the
  user's own code and tests (as `cargo test` would) and may use `local`; it prints which backend it
  used.

### 5. The harness and the answer to "how does a container reach a hub on 127.0.0.1?"
**It does not need to.** The agent loop — the part that talks to the model — runs **inside the
`9aihub` process on the host** and calls the hub at `http://127.0.0.1:<port>/v1/chat/completions`
over loopback, exactly like any local client. Only the **tools** the model calls execute in the
sandbox, and the sandbox has **no network at all**:
- `list_files`, `read_file`, `write_file` — done by the host process on the throwaway copy, with
  path confinement (relative paths only, no `..`, `.git/` refused, symlinks resolved and checked to
  stay inside the copy, 256 KiB per read/write).
- `run_command` — executed by the `Sandbox` backend with network off, the agent cache, the time
  and output limits. The model sees the exit code and the capped output.
- `finish` — ends the attempt.

Options evaluated:
| Option | macOS | Linux | Keeps ADR-008/010 guarantees? | Verdict |
|---|---|---|---|---|
| A. Agent outside any container in a throwaway **worktree**, "network only to the hub" | yes | yes | Worktree shares `.git` → history leak (spec forbids). Restricting a host process to one destination needs per-process firewalling (pf/nftables + root), not portable | rejected |
| B. Docker `--network host` | **no** (Docker Desktop's "host" is the Linux VM, not the Mac) | yes | Container sees *every* loopback service of the host (admin API, databases, other dev servers) and the full network | rejected |
| C. `host.docker.internal` + a second hub listener on the docker bridge with a per-run token | yes (Docker Desktop forwards to host loopback, and the peer then *looks local*) | needs binding the bridge IP (`172.17.0.1`), reachable from every container on the host | New listener and a new "looks local" path; every request on it would have to be forced public (hub key only) to avoid ADR-008's local privileges; the container still has general egress unless an extra egress proxy is added | rejected for stage 1; kept as the path for external harnesses (§9) |
| D. Unix socket mounted into the container | **no** for arbitrary sockets across Docker Desktop's VM file sharing (only the docker socket is special-cased) | yes | Needs a unix-socket listener in the hub; socket file permissions become the auth boundary | rejected (not portable) |
| **E. Harness on the host, tools in a no-network sandbox** | yes | yes | Hub stays loopback-only, no new listener, no new request class; the agent's traffic is an ordinary local request with a hub key | **chosen** |

Consequences of E: the "same harness for every model" requirement holds by construction
(`9aihub-mini/1`), there are no personal hooks/MCP servers/memory to isolate, and the harness's exit
is deterministic (see §8). The cost is that the score is for this simple harness, not for Claude
Code or OpenCode; the report names the harness.

**Model pinning.** Requests send `provider/model`, never `hub/…` or a combo; the CLI refuses names
that do not resolve to a catalog model (an unknown `provider/model` would otherwise fall through to
the default profile). After each attempt the ledger rows of the run's key in the attempt's time
window are read; if any row was served by another provider/model, or the ledger has fewer rows
than calls made, the attempt is `invalid` and excluded.

**Per-run hub key** (ADR-008): `prove-<run id>`, model allowlist = exactly the run's models,
`daily_usd` and `monthly_usd` = the budget, expiry = 24 h, revoked when the run ends (RAII guard on
every exit path). The hub enforces it even under concurrency. On top, the harness keeps a per-attempt
USD cap (`--attempt-usd`, default `2 × budget / attempts`, never above the budget) from the usage in
each response priced by the catalog; crossing it ends the attempt as `over_budget`.

### 6. Grading
In a **fresh** export of the parent: apply the attempt's patch (`git apply`), overwrite the commit's
test files (and delete test files the commit deleted) from the original commit, run the test command
in the sandbox with no network and the oracle cache. Outcomes: `pass`, `fail`, `timeout`,
`over_budget`, `infra_error` (hub 429 not caused by the key, 5xx, connection errors), `invalid`
(wrong model served). `infra_error` is retried once, then excluded from the pass rate and shown
separately. An empty patch is graded too (it fails, unless the oracle was wrong).

### 7. Paid-run gate and cost estimate
`run` without `--dry-run` refuses unless **all** of: `[prove] allow_paid = true` in config.toml
(default false), `--budget-usd > 0`, `--yes`, a real sandbox (or `--unsafe-local`), ≥ 5 saved tasks,
every model in the catalog, and the hub answering `/health`. Every missing item is listed.

Estimate per attempt from the task's size: `input = turns × (4 000 + 3 × touched_tokens)`,
`output = 1 500 × turns / 4 + 2 × diff_tokens`, `turns = 12`, with `touched_tokens` ≈ bytes of
the files the commit touched ÷ 4 and `diff_tokens` ≈ changed lines × 12. Priced with the catalog
(cache reads ignored → the estimate is conservative). The plan prints per-model and total
estimates, the cap, the providers that will receive repo code, and a warning for free-tier models
whose terms may allow training on prompts (the catalog has no data-use field yet, so the user must
name such models explicitly — every run model is named explicitly anyway).

### 8. Harness exit (open question 3)
For the built-in harness, an attempt ends for exactly one recorded reason: `finish` called, a reply
without tool calls, the turn cap (40), the attempt time limit (20 min), the attempt USD cap, or an
HTTP/infra error. Each maps to an outcome, so no CLI exit-code heuristics are needed. For external
CLIs (§9) this remains open: Claude Code's `-p --output-format json` reports `is_error`/`subtype`,
Codex `exec --json` emits a final `turn.completed`/`error` event; neither has been verified in a
sandbox yet.

### 9. Open questions from the spec — answers
1. **Container ↔ hub on 127.0.0.1 (macOS, Windows, Linux) without opening the hub to the LAN:**
   option E above — the model client runs on the host over loopback; the container has no network.
   Works identically on all three OSes with Docker Desktop, bubblewrap or no runtime. If external
   harnesses are added later they need option C with three extra rules: the bridge listener only
   accepts the run's hub key and classifies every request as public; it binds only the bridge
   address and closes when the run ends; the container's egress is otherwise `none`/internal.
2. **Dependencies ahead of time, since grading has no network:** yes. A per-task **prepare** step
   (detected or `--prepare-cmd`) runs with network in the export *before* the baseline commit;
   everything it creates that `.gitignore` covers (`node_modules`, `.venv`, `target`) is outside
   the diff. Registry caches (`CARGO_HOME`, npm, Go module cache) live in `prove/cache/*` and are
   reused across tasks, so later tasks are offline-fast. Oracle runs, agent commands and grading
   then run with network off (`CARGO_NET_OFFLINE=true`, `npm_config_offline=true`,
   `GOFLAGS=-mod=mod` + `GOPROXY=off`). A task whose tests need the network fails the oracle and
   is dropped.
3. **How reliably each harness reports a clean exit:** see §8 — deterministic for the built-in
   harness; unverified for external CLIs, which are out of stage 1.

## Alternatives considered (beyond §5)
| Alternative | Pros | Cons | Why not |
|---|---|---|---|
| Claude Code / OpenCode as the harness (spec) | Scores match a real agent | Needs the container→hub path (§5 C), isolated config dirs, and exit parsing per CLI; their own system prompts and tools differ per vendor | Stage 2 option; built-in harness first |
| `gix` instead of the `git` CLI | No external binary | Large dependency tree; archive/apply support incomplete; every developer has `git` | git CLI |
| Files under the data dir instead of SQLite | No migration | Two persistence stories; reports need joins | SQLite v6; patches as files |
| LLM judge for grading | Works without tests | Non-deterministic, costs money, gameable | Tests only (spec non-goal) |
| Scan using the user's real working tree | Fast (warm build cache) | Mutates the user's checkout; tests could touch their files | Always a throwaway export |

## Consequences
- Positive: $0 scan that tells the user how many of their commits are gradable; paid runs gated
  three ways and capped by the hub itself; nothing leaves the machine except the prompts and tool
  results sent to the chosen models; hub's network posture unchanged.
- Negative: scores are for `9aihub-mini/1`; cold Rust/JS builds make scan slow (minutes per
  candidate on large workspaces); `local` backend protects the environment but not the filesystem
  or network; disk use is not capped.
- Schema v6 (three tables). Config gains `[prove]`.

## Threat model
| Threat | Mitigation | Test |
|---|---|---|
| Agent reads the answer from history | `git archive` export + fresh `git init`; no `.git` from the user | `export_has_no_history` |
| Agent reads the user's tree or home secrets | Throwaway copy; file tools confined; bwrap/docker hide home; env scrubbed | `file_tools_are_confined`, `sandbox_env_is_scrubbed`, `bwrap_hides_home_and_has_no_network` |
| Agent exfiltrates code over the network | Commands run with network off (docker/bwrap); model traffic only to the chosen models via the hub | `bwrap_hides_home_and_has_no_network` |
| Runaway spend | Config flag + budget + `--yes`; per-run hub key with USD caps and model allowlist, revoked at the end; per-attempt cap | `paid_run_refused_without_flag_budget_yes`, `e2e_mock_run_grades_attempts` |
| Wrong model silently serves the attempt | `provider/model` only, catalog check, ledger verification → `invalid` | `ledger_mismatch_marks_invalid` |
| Fork bomb / endless output / hang | Process-group kill on timeout, output cap, docker pids/memory limits | `sandbox_timeout_kills_group`, `sandbox_caps_output` |
| Leftover temp copies of the code | RAII cleanup + stale-dir sweep | `workspace_is_removed_on_drop_and_stale_dirs_are_swept`, `slot_workspaces_reuse_one_path_and_clean_up` |
| Model plants `.git/config` (fsmonitor, filters) that host git would run | Git dir outside the mounted tree; config isolation flags | `model_cannot_plant_git_config_for_the_host`, `bwrap_hides_home_and_has_no_network` (git dir invisible) |
| Model plants a symlink where grading writes the commit's tests | Remove the entry first, confine parents | `grading_overlay_never_writes_through_model_symlinks` |
| Docker socket reachable from the sandbox (unix sockets ignore network namespaces) | bwrap binds `/dev/null` over it; docker never mounts it | `bwrap_hides_home_and_has_no_network` |
| Shared agent cache poisoned by one model for the next | Accepted for stage 1 (registry caches only; the answer is never in it); per-model caches are a follow-up | — |
| Secrets in a commit become a task prompt sent to a provider | Secret-shaped diffs are never candidates; Secret Shield (ADR-015) still applies to all hub traffic | `secret_commits_are_skipped` |
