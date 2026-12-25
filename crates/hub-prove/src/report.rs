//! `9aihub prove report` (spec §4): per model pass rate with a 95 % Wilson
//! interval, cost per attempt and per pass, median time, excluded attempts.

use std::collections::BTreeSet;

use hub_store::{ProveAttempt, ProveRun};
use serde::Serialize;

/// Valid tasks below which the report is "directional only".
pub const MIN_VALID_FOR_WINNER: usize = 10;

/// 95 % Wilson score interval for `k` successes of `n`.
pub fn wilson(k: usize, n: usize) -> (f64, f64) {
    if n == 0 {
        return (0.0, 1.0);
    }
    let z = 1.959_963_984_540_054_f64;
    let n_f = n as f64;
    let p = k as f64 / n_f;
    let z2 = z * z;
    let denom = 1.0 + z2 / n_f;
    let center = (p + z2 / (2.0 * n_f)) / denom;
    let half = z * ((p * (1.0 - p) / n_f) + z2 / (4.0 * n_f * n_f)).sqrt() / denom;
    ((center - half).max(0.0), (center + half).min(1.0))
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ModelRow {
    pub model: String,
    pub attempts: usize,
    /// Attempts that count (not `infra_error` / `invalid`).
    pub valid: usize,
    pub passes: usize,
    pub pass_rate: f64,
    pub ci_low: f64,
    pub ci_high: f64,
    pub cost_usd: f64,
    pub cost_per_attempt: f64,
    /// `None` when nothing passed.
    pub cost_per_pass: Option<f64>,
    pub median_secs: f64,
    pub excluded_infra: usize,
    pub excluded_invalid: usize,
    pub timeouts: usize,
    pub over_budget: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub run_id: String,
    pub created_at_ms: i64,
    pub harness: String,
    pub sandbox: String,
    pub tasks: usize,
    pub rows: Vec<ModelRow>,
    /// True with fewer than 10 valid tasks or overlapping intervals.
    pub directional: bool,
    /// Best model whose interval does not overlap any other (only when not directional).
    pub winner: Option<String>,
    /// Cheapest per pass among the models whose interval overlaps the best one.
    pub cheapest_comparable: Option<String>,
    pub notes: Vec<String>,
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let m = v.len() / 2;
    if v.len() % 2 == 0 {
        (v[m - 1] + v[m]) / 2.0
    } else {
        v[m]
    }
}

pub fn build(run: &ProveRun, attempts: &[ProveAttempt]) -> Report {
    let mut rows = Vec::new();
    for m in &run.models {
        let mine: Vec<&ProveAttempt> = attempts.iter().filter(|a| &a.model == m).collect();
        let valid: Vec<&&ProveAttempt> = mine
            .iter()
            .filter(|a| a.outcome != "infra_error" && a.outcome != "invalid")
            .collect();
        let passes = valid.iter().filter(|a| a.outcome == "pass").count();
        let cost: f64 = mine.iter().map(|a| a.cost_usd).sum();
        let (lo, hi) = wilson(passes, valid.len());
        rows.push(ModelRow {
            model: m.clone(),
            attempts: mine.len(),
            valid: valid.len(),
            passes,
            pass_rate: if valid.is_empty() {
                0.0
            } else {
                passes as f64 / valid.len() as f64
            },
            ci_low: lo,
            ci_high: hi,
            cost_usd: cost,
            cost_per_attempt: if mine.is_empty() {
                0.0
            } else {
                cost / mine.len() as f64
            },
            cost_per_pass: (passes > 0).then_some(cost / passes as f64),
            median_secs: median(
                valid
                    .iter()
                    .map(|a| a.duration_ms as f64 / 1000.0)
                    .collect(),
            ),
            excluded_infra: mine.iter().filter(|a| a.outcome == "infra_error").count(),
            excluded_invalid: mine.iter().filter(|a| a.outcome == "invalid").count(),
            timeouts: valid.iter().filter(|a| a.outcome == "timeout").count(),
            over_budget: valid.iter().filter(|a| a.outcome == "over_budget").count(),
        });
    }
    rows.sort_by(|a, b| {
        b.pass_rate
            .partial_cmp(&a.pass_rate)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                a.cost_per_pass
                    .unwrap_or(f64::INFINITY)
                    .partial_cmp(&b.cost_per_pass.unwrap_or(f64::INFINITY))
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    let tasks: BTreeSet<&str> = attempts.iter().map(|a| a.task_id.as_str()).collect();
    let min_valid = rows.iter().map(|r| r.valid).min().unwrap_or(0);
    let best = rows.first();
    let overlaps = |a: &ModelRow, b: &ModelRow| a.ci_low <= b.ci_high && b.ci_low <= a.ci_high;
    let any_overlap = best.is_some_and(|b| rows.iter().skip(1).any(|r| overlaps(b, r)));
    let directional = min_valid < MIN_VALID_FOR_WINNER || any_overlap || rows.len() < 2;
    let winner = (!directional)
        .then(|| best.map(|b| b.model.clone()))
        .flatten();
    let cheapest_comparable = best.and_then(|b| {
        rows.iter()
            .filter(|r| r.passes > 0 && overlaps(b, r))
            .min_by(|x, y| {
                x.cost_per_pass
                    .unwrap_or(f64::INFINITY)
                    .partial_cmp(&y.cost_per_pass.unwrap_or(f64::INFINITY))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|r| r.model.clone())
    });
    let mut notes = vec![
        format!(
            "Harness {}; every model got the same prompt (the commit message) and tools.",
            run.harness
        ),
        "Public repositories may be in the models' training data, which inflates scores.".into(),
        "Losing results are shown too. Nothing was uploaded.".into(),
    ];
    if directional {
        notes.insert(
            0,
            format!(
                "Directional only: fewer than {MIN_VALID_FOR_WINNER} valid tasks per model or \
                 overlapping 95% intervals, so no winner is declared."
            ),
        );
    }
    Report {
        run_id: run.id.clone(),
        created_at_ms: run.created_at_ms,
        harness: run.harness.clone(),
        sandbox: run.sandbox.clone(),
        tasks: tasks.len(),
        rows,
        directional,
        winner,
        cheapest_comparable,
        notes,
    }
}

/// Plain-text table.
pub fn render(r: &Report) -> String {
    let mut s = format!(
        "Prove run {} · {} task(s) · harness {} · sandbox {}\n\n",
        &r.run_id[..r.run_id.len().min(12)],
        r.tasks,
        r.harness,
        r.sandbox
    );
    s.push_str(&format!(
        "{:<36} {:>9} {:>15} {:>10} {:>10} {:>9} {:>9}\n",
        "model", "pass", "95% interval", "$/attempt", "$/pass", "median", "excluded"
    ));
    for row in &r.rows {
        s.push_str(&format!(
            "{:<36} {:>9} {:>15} {:>10} {:>10} {:>8.0}s {:>9}\n",
            row.model,
            format!("{}/{}", row.passes, row.valid),
            format!("{:.0}–{:.0}%", row.ci_low * 100.0, row.ci_high * 100.0),
            format!("${:.4}", row.cost_per_attempt),
            row.cost_per_pass
                .map(|c| format!("${c:.4}"))
                .unwrap_or_else(|| "—".into()),
            row.median_secs,
            row.excluded_infra + row.excluded_invalid,
        ));
    }
    s.push('\n');
    if let Some(w) = &r.winner {
        s.push_str(&format!("Winner: {w}\n"));
    }
    if let Some(c) = &r.cheapest_comparable {
        s.push_str(&format!(
            "Cheapest per pass among models not distinguishable from the best: {c}\n"
        ));
    }
    for n in &r.notes {
        s.push_str(&format!("· {n}\n"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wilson_matches_known_values() {
        let (lo, hi) = wilson(8, 10);
        assert!((lo - 0.4902).abs() < 1e-3, "{lo}");
        assert!((hi - 0.9433).abs() < 1e-3, "{hi}");
        assert_eq!(wilson(0, 0), (0.0, 1.0));
        let (lo, _) = wilson(0, 5);
        assert_eq!(lo, 0.0);
    }

    fn att(model: &str, task: &str, outcome: &str, cost: f64, ms: u64) -> ProveAttempt {
        ProveAttempt {
            id: format!("{model}{task}"),
            run_id: "r".into(),
            task_id: task.into(),
            model: model.into(),
            outcome: outcome.into(),
            input_tokens: 0,
            output_tokens: 0,
            cost_usd: cost,
            duration_ms: ms,
            turns: 1,
            requests: 1,
            invalid_reason: None,
            created_at_ms: 0,
        }
    }

    #[test]
    fn report_excludes_infra_and_stays_directional() {
        let run = ProveRun {
            id: "run1".into(),
            repo: "/r".into(),
            created_at_ms: 0,
            finished_at_ms: None,
            models: vec!["a/x".into(), "b/y".into()],
            tasks: 3,
            budget_usd: 5.0,
            attempt_usd: 1.0,
            key_id: None,
            harness: crate::HARNESS.into(),
            sandbox: "bwrap".into(),
            status: "done".into(),
        };
        let a = vec![
            att("a/x", "t1", "pass", 0.2, 10_000),
            att("a/x", "t2", "pass", 0.2, 20_000),
            att("a/x", "t3", "infra_error", 0.0, 1_000),
            att("b/y", "t1", "pass", 0.02, 30_000),
            att("b/y", "t2", "fail", 0.02, 40_000),
            att("b/y", "t3", "timeout", 0.02, 50_000),
        ];
        let r = build(&run, &a);
        assert_eq!(r.tasks, 3);
        assert!(r.directional);
        assert_eq!(r.winner, None);
        let x = &r.rows[0];
        assert_eq!(
            (x.model.as_str(), x.passes, x.valid, x.excluded_infra),
            ("a/x", 2, 2, 1)
        );
        assert!((x.cost_per_pass.unwrap() - 0.2).abs() < 1e-9);
        assert_eq!(x.median_secs, 15.0);
        let y = &r.rows[1];
        assert_eq!((y.passes, y.valid, y.timeouts), (1, 3, 1));
        assert!((y.cost_per_pass.unwrap() - 0.06).abs() < 1e-9);
        assert_eq!(r.cheapest_comparable.as_deref(), Some("b/y"));
        let text = render(&r);
        assert!(text.contains("Directional only"));
        assert!(text.contains("a/x") && text.contains("b/y"));
    }
}
