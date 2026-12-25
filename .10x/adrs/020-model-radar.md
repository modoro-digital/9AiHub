# ADR-020: Model radar (daily new-model and price detection)

**Status:** Accepted · **Date:** 2026-12-25 · **Feature:** model-radar
**Author:** 10x-Team (Architect + DevOps + Security)
**Builds on:** ADR-002 (declarative provider registry), ADR-013 (signed catalog)

## Context
`providers/*.toml` (118 files) is the source of truth for models, prices and context windows.
Keeping it current is manual: someone has to notice a new model or a price cut, check the
provider's page and edit the file. ADR-013 ships whatever lands on `main` to every hub within a
day, so the bottleneck is now *noticing*, not distributing.

[models.dev](https://models.dev) is an open (MIT, <https://github.com/sst/models.dev/blob/HEAD/LICENSE>)
community database of model specs and prices, published as one JSON file,
`https://models.dev/api.json`. 54 of our files already cite it (via mastra.ai) as their source.
Its shape (documented in the repo README, "API"):

```json
{ "<provider id>": { "id": "...", "name": "...", "doc": "...", "api": "...",
    "models": { "<model id>": { "id": "...", "name": "...", "release_date": "YYYY-MM-DD",
        "tool_call": true, "reasoning": true, "attachment": false, "status": "deprecated",
        "modalities": { "input": ["text", "image"], "output": ["text"] },
        "cost": { "input": 1.25, "output": 10, "cache_read": 0.125, "cache_write": 1.5 },
        "limit": { "context": 400000, "output": 128000 } } } } }
```

Costs are USD per 1M tokens and limits are tokens, the same units as our files. No API key, no
rate-limit or terms beyond the MIT licence are documented; we fetch it once a day.

Forces: prices are money: a wrong number makes budgets, `cheapest-first` combos and cost reports
lie for every hub. Third-party data is sometimes wrong, stale or uses another tier (batch,
off-peak, long-context). We must not pay for anything, store secrets, or push to `main`.

## Decision

### `model-radar`, a bin of `hub-registry`
`model-radar --source api.json --providers providers --date YYYY-MM-DD --summary out.md`
(logic in `hub_registry::radar`, so tests call it directly).

* **No network in the tool.** The workflow downloads `api.json` with `curl` (size-capped); the
  tool reads a local file (≤ 64 MiB). Tests use fixture files. hub-registry gains no HTTP/TLS
  dependency; the only new dependency is `toml_edit` 0.22, already in the tree through `toml`.
* **Explicit mapping** (`crates/hub-registry/model-radar.toml`): our provider id → models.dev id
  and a policy for new models: `add` (first-party labs: append them), `report` (aggregators with
  hundreds of models: list only, the default) or `ignore`. Providers not in the table are skipped.
  Mapping entries missing from the source are listed in the summary so a wrong id is visible.
* **Matching**: an upstream model matches ours by id or alias, case-insensitively.
* **What it reports and edits**
  - price changes (input, output, cache read, cache write; only fields both sides have) → value
    updated in place, comments and layout kept (`toml_edit`);
  - context / max-output changes → updated in place;
  - new models (policy `add`, not deprecated, text output, context > 0, a non-zero price) →
    appended as a `[[models]]` table preceded by `# from models.dev YYYY-MM-DD, unverified`,
    newest first, at most 5 per provider per run;
  - models we list that are missing upstream → **report only, never deleted**.
* **Rounding is not a change**: price differences under 1% and limit differences under 5% are
  ignored and counted (the first live run showed dozens of 1,000,000 vs 1,048,576 contexts and
  currency-conversion residue such as 0.3 vs 0.29985).
* **Guard rails** (a guarded change is listed under "Needs check" and **not** applied):
  a price that changes by more than 5× either way, drops to 0, or rises from 0; a new model whose
  price is 0. At most 40 applied changes per run (the rest are listed as deferred). A file or a
  model can opt out with a comment, `# model-radar: pinned`: before the first `[[models]]` it pins
  the whole file, inside or just above a `[[models]]` table it pins that model. Pinned items are
  listed, never touched. A comment, not a field, so the registry schema and the signed catalog do
  not change.
* Every edited file is re-parsed with the registry's own parser and validator; if one fails, the
  run fails and nothing is proposed.
* The summary (Markdown) gives, per change, the old and new value, a link to the models.dev source
  file and the provider's own page (the first `# verified:` URL of our file, else `docs`).

### Workflow `.github/workflows/model-radar.yml`
Daily at 02:00 UTC and on `workflow_dispatch`: fetch → `model-radar` → if `providers/` changed,
run `cargo test -p hub-registry` → open or update **one** PR from `bot/model-radar` to `main`,
label `model-radar`, body = the summary. The job summary always gets the report, also when
nothing changed.

* A pull request that changes the radar (code, mapping, workflow) triggers a dry run of the same
  job: report in the job summary and log, the PR step skipped.
* **No third-party PR action**: plain `git` + the preinstalled `gh` with `GITHUB_TOKEN`
  (`contents: write`, `pull-requests: write`, `issues: write` for the label). Nothing to pin, no
  extra supply-chain surface. No secrets are required.
* The branch is rebuilt from `main` every run and force-pushed, **unless** someone else has pushed
  commits to it (any author other than `github-actions[bot]`): then the run leaves the branch and
  PR alone and says so in the job summary, so reviewer fixes are never overwritten.
* **CI on bot PRs.** GitHub does not start workflows for events caused by `GITHUB_TOKEN`, so the
  PR's checks do not run on their own. The radar runs `cargo test -p hub-registry` (every provider
  file parses and validates) before opening the PR and says so in the body. To run full CI, a
  maintainer closes and reopens the PR (or pushes a commit). An optional `MODEL_RADAR_TOKEN`
  secret (fine-grained PAT, contents + pull requests on this repo) is used instead of
  `GITHUB_TOKEN` when present, which makes CI run normally; it is not required.
* **Never merged automatically, never pushed to `main`.** No auto-merge is requested; branch
  protection should require a review.

### Signed catalog
Unchanged. The radar only proposes edits to `providers/`; when a person merges the PR, the
existing `catalog.yml` builds and signs the catalog as for any other provider change.

## Alternatives considered
* **Fetch inside the Rust tool (reqwest)**: adds TLS to hub-registry's maintainer bin and needs
  wiremock tests; `curl` in the workflow is simpler and keeps tests offline.
* **`peter-evans/create-pull-request`**: fine, but one more third-party action with write access;
  `gh` covers the one-PR flow in a few lines.
* **Auto-merge small price changes**: rejected. Prices are user-visible money; models.dev
  sometimes lists another tier than our files (e.g. DeepSeek peak vs off-peak). A person reviews
  every change.
* **A `pinned` field in `ModelInfo`**: would change the catalog schema for older binaries; a
  comment does the job.
* **Scrape provider price pages**: per-provider parsers, brittle, often against their terms.

## Consequences
* A daily PR at most, small enough to review (≤ 40 changes), with links to check each number.
* New models from labs appear as unverified entries: the reviewer checks the provider's page,
  fixes the caps/aliases and removes the `unverified` comment (or leaves it; it is harmless).
* models.dev outages or schema changes fail the job (visible in Actions), never `main`.
* Coverage is limited to mapped providers; adding a mapping line is a one-line PR.
* The maintainer must allow Actions to create PRs: Settings → Actions → General → Workflow
  permissions → "Allow GitHub Actions to create and approve pull requests".
