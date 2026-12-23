//! `9aihub prove scan|tasks|drop|run|report` (ADR-016): replay your own commits on
//! several models through the hub and grade them with the commit's tests.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use hub_prove::grade::Env;
use hub_prove::plan::{self, GateInput, Plan};
use hub_prove::runner::{self, RunContext};
use hub_prove::sandbox::{self, Limits, SandboxKind};
use hub_prove::scan::{self, ScanOptions, ScanReport};
use hub_store::{Paths, Store};

use crate::{load_config, local_base_url, registry, server_running};

#[derive(clap::Subcommand)]
pub enum ProveCmd {
    /// Find commits that can be replayed and verify them with their own tests ($0, sends no code anywhere)
    Scan {
        /// Repository (default: the current directory)
        #[arg(long)]
        repo: Option<PathBuf>,
        /// Commits to examine, newest first
        #[arg(long, default_value_t = 200)]
        limit: usize,
        /// Only commits after this date (anything `git log --since` accepts)
        #[arg(long)]
        since: Option<String>,
        /// Stop after this many verified tasks
        #[arg(long, default_value_t = 10)]
        max_tasks: usize,
        /// Test command instead of detection (e.g. "cargo test -p mycrate")
        #[arg(long)]
        test_cmd: Option<String>,
        /// Most changed code files (source + tests) a task may have
        #[arg(long, default_value_t = 20)]
        max_files: u32,
        /// Most changed code lines a task may have
        #[arg(long, default_value_t = 800)]
        max_lines: u32,
        /// Dependency fetch command instead of detection ("none" to skip)
        #[arg(long)]
        prepare_cmd: Option<String>,
        /// auto (default), docker, bwrap or local
        #[arg(long)]
        sandbox: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List the saved tasks of a repository with their prompts
    Tasks {
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Exclude a task (id or commit SHA prefix) whose prompt is poor; --restore undoes it
    Drop {
        id: String,
        #[arg(long)]
        restore: bool,
    },
    /// Plan (and, only when every safeguard is met, run) attempts: --dry-run spends nothing
    Run {
        /// Pinned provider/model names, comma-separated
        #[arg(long, value_delimiter = ',', required = true)]
        models: Vec<String>,
        /// How many saved tasks to use (newest first)
        #[arg(long, default_value_t = 5)]
        tasks: usize,
        /// Hard USD cap for the whole run (a real run requires it)
        #[arg(long = "budget-usd", visible_alias = "max-usd")]
        budget_usd: Option<f64>,
        /// USD cap per attempt (default: 2 × budget / attempts)
        #[arg(long)]
        attempt_usd: Option<f64>,
        /// Print the plan and the cost estimate only
        #[arg(long)]
        dry_run: bool,
        /// Confirm a real run after reading the plan
        #[arg(long)]
        yes: bool,
        /// Allow running model-written commands without a container/bwrap sandbox
        #[arg(long)]
        unsafe_local: bool,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        sandbox: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Results of a run (default: the latest)
    Report {
        #[arg(long)]
        run: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

fn prove_dir(paths: &Paths) -> PathBuf {
    paths.data_dir.join("prove")
}

fn repo_of(repo: Option<PathBuf>) -> Result<PathBuf> {
    let p = match repo {
        Some(p) => p,
        None => std::env::current_dir()?,
    };
    hub_prove::git::toplevel(&p).with_context(|| format!("{} is not a git repository", p.display()))
}

fn sandbox_kind(flag: Option<&str>, cfg: &hub_store::ProveConfig) -> Result<SandboxKind> {
    flag.unwrap_or(&cfg.sandbox)
        .parse::<SandboxKind>()
        .map_err(anyhow::Error::msg)
}

fn short(s: &str) -> &str {
    &s[..s.len().min(10)]
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or("")
}

pub async fn run(paths: &Paths, cmd: ProveCmd) -> Result<()> {
    let cfg = load_config(paths)?;
    let store = Store::open(&paths.db_file).context("cannot open the database")?;
    match cmd {
        ProveCmd::Scan {
            repo,
            limit,
            since,
            max_tasks,
            test_cmd,
            max_files,
            max_lines,
            prepare_cmd,
            sandbox: sb,
            json,
        } => {
            let repo = repo_of(repo)?;
            let kind = sandbox_kind(sb.as_deref(), &cfg.prove)?;
            let sandbox = sandbox::choose(kind, cfg.prove.image.clone())?;
            let dir = prove_dir(paths);
            let work = dir.join("work");
            let cache = dir.join("cache").join("oracle");
            sandbox::sweep_stale(&work, Duration::from_secs(6 * 3600));
            let opts = ScanOptions {
                limit,
                since,
                max_tasks,
                test_cmd: test_cmd.or_else(|| cfg.prove.test_cmd.clone()),
                prepare_cmd: prepare_cmd.or_else(|| cfg.prove.prepare_cmd.clone()),
                size: hub_prove::select::SizeLimits {
                    max_files,
                    max_lines,
                },
                ..ScanOptions::new(repo)
            };
            let limits = Limits {
                timeout: Duration::from_secs(cfg.prove.timeout_secs.max(1)),
                output_limit: cfg.prove.output_limit,
            };
            if !json {
                eprintln!(
                    "Scanning (sandbox: {}{}). Nothing is sent to any model.",
                    sandbox.name(),
                    if sandbox.isolates_network() {
                        ", tests run without network"
                    } else {
                        "; no filesystem/network isolation: install Docker or bubblewrap for that"
                    }
                );
            }
            let report = tokio::task::block_in_place(|| {
                let env = Env {
                    sandbox: sandbox.as_ref(),
                    work: &work,
                    cache: &cache,
                    limits,
                    slot: Some("oracle"),
                };
                // Progress goes to stderr also with --json (stdout stays one JSON
                // document), so a long or interrupted scan shows where it was.
                scan::scan(&opts, env, Some(&store), &mut |l| eprintln!("{l}"))
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print_scan(&report);
            }
            Ok(())
        }
        ProveCmd::Tasks { repo, json } => {
            let repo = repo_of(repo)?;
            let tasks = store.list_prove_tasks(&repo.to_string_lossy())?;
            if json {
                let v: Vec<_> = tasks
                    .iter()
                    .map(|t| {
                        let mut v = serde_json::to_value(t).unwrap_or_default();
                        v["prompt"] = scan::prompt(&repo, &t.commit_sha)
                            .unwrap_or_default()
                            .into();
                        v
                    })
                    .collect();
                println!("{}", serde_json::to_string_pretty(&v)?);
                return Ok(());
            }
            if tasks.is_empty() {
                println!(
                    "No saved tasks for {}. Run `9aihub prove scan` first.",
                    repo.display()
                );
                return Ok(());
            }
            for t in &tasks {
                let prompt = scan::prompt(&repo, &t.commit_sha).unwrap_or_default();
                println!(
                    "{} {}{} · {} files, {} lines · {}",
                    short(&t.commit_sha),
                    if t.dropped { "[dropped] " } else { "" },
                    first_line(&prompt),
                    t.files,
                    t.lines,
                    t.test_cmd
                );
            }
            Ok(())
        }
        ProveCmd::Drop { id, restore } => {
            store.set_prove_task_dropped(&id, !restore)?;
            println!(
                "{} task {id}.",
                if restore { "Restored" } else { "Dropped" }
            );
            Ok(())
        }
        ProveCmd::Run {
            models,
            tasks,
            budget_usd,
            attempt_usd,
            dry_run,
            yes,
            unsafe_local,
            repo,
            sandbox: sb,
            json,
        } => {
            let repo = repo_of(repo)?;
            let reg = registry(paths);
            let pinned = plan::resolve_models(&reg, &models).map_err(anyhow::Error::msg)?;
            let saved: Vec<_> = store
                .list_prove_tasks(&repo.to_string_lossy())?
                .into_iter()
                .filter(|t| !t.dropped)
                .collect();
            let available = saved.len();
            let chosen: Vec<_> = saved.into_iter().take(tasks.max(1)).collect();
            let p = plan::build(&chosen, pinned, budget_usd, attempt_usd);
            let kind = sandbox_kind(sb.as_deref(), &cfg.prove)?;
            let sandbox: Arc<dyn hub_prove::Sandbox> =
                Arc::from(sandbox::choose(kind, cfg.prove.image.clone())?);
            let isolates = sandbox.isolates_network() && sandbox.isolates_home();
            let hub_up = server_running(&cfg).await;
            let problems = plan::gate(GateInput {
                allow_paid: cfg.prove.allow_paid,
                budget_usd,
                yes,
                sandbox_isolates: isolates,
                unsafe_local,
                tasks_available: available.min(chosen.len()),
                hub_up,
            });
            if json {
                let v = serde_json::json!({
                    "plan": p,
                    "sandbox": sandbox.name(),
                    "dry_run": dry_run,
                    "blocked_by": problems,
                });
                println!("{}", serde_json::to_string_pretty(&v)?);
            } else {
                print_plan(&p, sandbox.name());
            }
            if dry_run {
                if !json {
                    if problems.is_empty() {
                        println!("\nDry run: nothing was sent. A real run would be allowed (add --yes without --dry-run).");
                    } else {
                        println!("\nDry run: nothing was sent. A real run would also need:");
                        for x in &problems {
                            println!("  - {x}");
                        }
                    }
                }
                return Ok(());
            }
            if !problems.is_empty() {
                let mut msg = String::from("refusing to start a paid run:");
                for x in &problems {
                    msg.push_str(&format!("\n  - {x}"));
                }
                bail!(msg);
            }
            if let Some(b) = budget_usd {
                if p.estimate_usd > b {
                    eprintln!(
                        "warning: the estimate (${:.2}) is above the budget (${b:.2}); the run stops at the budget",
                        p.estimate_usd
                    );
                }
            }
            if sandbox.name() == "local" {
                eprintln!(
                    "warning: --unsafe-local: model-written commands run as plain processes with \
                     your file permissions and network access (environment scrubbed, HOME redirected)"
                );
            }
            let ctx = RunContext {
                store: Store::open(&paths.db_file)?,
                sandbox,
                prove_dir: prove_dir(paths),
                hub_url: local_base_url(&cfg),
                limits: Limits {
                    timeout: Duration::from_secs(cfg.prove.timeout_secs.max(1)),
                    output_limit: cfg.prove.output_limit,
                },
                max_turns: 40,
                attempt_timeout: Duration::from_secs(20 * 60),
                ledger_wait: Duration::from_secs(5),
            };
            let run_id = runner::execute(&ctx, &p, &chosen, &mut |l| eprintln!("{l}")).await?;
            let run = store.get_prove_run(&run_id)?;
            let attempts = store.list_prove_attempts(&run_id)?;
            let r = hub_prove::report::build(&run, &attempts);
            if json {
                println!("{}", serde_json::to_string_pretty(&r)?);
            } else {
                println!("\n{}", hub_prove::report::render(&r));
            }
            Ok(())
        }
        ProveCmd::Report { run, json } => {
            let run = match run {
                Some(id) => store.get_prove_run(&id)?,
                None => match store.list_prove_runs(1)?.into_iter().next() {
                    Some(r) => r,
                    None => {
                        println!("No Prove runs yet. Start with `9aihub prove scan`, then `9aihub prove run --dry-run`.");
                        return Ok(());
                    }
                },
            };
            let attempts = store.list_prove_attempts(&run.id)?;
            let r = hub_prove::report::build(&run, &attempts);
            if json {
                println!("{}", serde_json::to_string_pretty(&r)?);
            } else {
                print!("{}", hub_prove::report::render(&r));
            }
            Ok(())
        }
    }
}

fn print_scan(r: &ScanReport) {
    println!("\nRepository: {} · sandbox: {}", r.repo, r.sandbox);
    println!(
        "{:<10}  {:<14}  {:>5}  {:>5}  subject / reason",
        "commit", "status", "files", "lines"
    );
    for e in &r.entries {
        let detail = match &e.reason {
            Some(why) => format!("{} — {why}", e.subject),
            None => e.subject.clone(),
        };
        let detail: String = detail.chars().take(110).collect();
        println!(
            "{:<10}  {:<14}  {:>5}  {:>5}  {detail}",
            short(&e.sha),
            e.status,
            e.files,
            e.lines
        );
    }
    println!(
        "\nExamined {} commit(s), {} candidate(s) passed the static rules, {} usable task(s).",
        r.examined,
        r.candidates,
        r.tasks.len()
    );
    if !r.tasks.is_empty() {
        println!(
            "\nPrompts (the commit message; drop poor ones with `9aihub prove drop <commit>`):"
        );
        for t in &r.tasks {
            println!("  {}  {}", short(&t.task.commit_sha), first_line(&t.prompt));
        }
    }
    if r.too_few {
        println!(
            "\nFewer than {} usable tasks: Prove cannot grade this repository reliably yet. \
             Try a larger --limit, an older --since, or --test-cmd.",
            hub_prove::MIN_TASKS
        );
    }
}

fn print_plan(p: &Plan, sandbox: &str) {
    println!(
        "Prove plan: {} task(s) × {} model(s) = {} attempt(s) · harness {} · sandbox {sandbox}",
        p.tasks.len(),
        p.models.len(),
        p.attempts.len(),
        hub_prove::HARNESS
    );
    println!(
        "{:<40} {:>8} {:>12} {:>12} {:>10}",
        "model", "attempts", "input tok", "output tok", "est. USD"
    );
    for m in &p.per_model {
        println!(
            "{:<40} {:>8} {:>12} {:>12} {:>10}{}",
            m.model,
            m.attempts,
            m.input_tokens,
            m.output_tokens,
            format!("${:.2}", m.usd),
            if m.free_tier {
                "  (free tier: check whether its terms allow training on your code)"
            } else {
                ""
            }
        );
    }
    println!(
        "Estimated total: ${:.2} (catalog prices, no cache discount)",
        p.estimate_usd
    );
    match p.budget_usd {
        Some(b) => println!(
            "Budget cap: ${b:.2} (temporary hub key, revoked after the run); per attempt: ${:.2}",
            p.attempt_usd.unwrap_or(b)
        ),
        None => println!("Budget cap: none given (--budget-usd)"),
    }
    println!(
        "Your repository code is sent to: {}. Prompts are your commit messages.",
        p.providers.join(", ")
    );
}
