//! Model radar (ADR-020) against fixture files: no network.

use std::path::Path;

use hub_registry::radar::{self, ChangeKind, Mapping, Options};
use hub_registry::Registry;

fn fixture(rel: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/radar")
        .join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn files() -> Vec<(String, String)> {
    ["acme.toml", "frozen.toml", "hostco.toml", "lonely.toml"]
        .iter()
        .map(|n| (n.to_string(), fixture(&format!("providers/{n}"))))
        .collect()
}

fn mapping() -> Mapping {
    Mapping::parse(&fixture("mapping.toml")).expect("mapping")
}

fn run(opts: &Options) -> radar::Outcome {
    radar::run(&fixture("api.json"), &files(), &mapping(), opts).expect("run")
}

fn edited<'a>(out: &'a radar::Outcome, file: &str) -> &'a str {
    out.edited
        .iter()
        .find(|(n, _)| n == file)
        .map(|(_, s)| s.as_str())
        .unwrap_or_else(|| panic!("{file} not edited"))
}

fn ids(changes: &[radar::Change]) -> Vec<String> {
    let mut v: Vec<String> = changes
        .iter()
        .map(|c| {
            let what = match &c.kind {
                ChangeKind::Price { field, .. } | ChangeKind::Limit { field, .. } => field,
                ChangeKind::NewModel(_) => "new",
            };
            format!("{}/{}/{what}", c.provider, c.model)
        })
        .collect();
    v.sort();
    v
}

#[test]
fn finds_price_limit_and_new_model_changes() {
    let out = run(&Options::new("2026-12-25"));
    let r = &out.report;
    assert_eq!(
        ids(&r.applied),
        [
            "acme/acme-large/context",
            "acme/acme-large/input_per_mtok",
            "acme/acme-large/max_output",
            "acme/acme-next/new",
            "hostco/vendor/model-a/input_per_mtok",
        ]
    );
    // 10x output, drop to 0, and a free new model need a person.
    assert_eq!(
        ids(&r.needs_check),
        [
            "acme/acme-free/new",
            "acme/acme-large/cache_read_per_mtok",
            "acme/acme-large/output_per_mtok",
        ]
    );
    assert!(r.needs_check.iter().all(|c| c.reason.is_some()));
    assert!(r.deferred.is_empty());
    assert_eq!(r.new_reported["hostco"], ["vendor/model-b"]);
    assert_eq!(r.missing_upstream["acme"], ["acme-small"]);
    assert_eq!(r.pinned, ["acme/acme-pinned", "frozen"]);
    assert_eq!(r.unknown_ours, ["ghost"]);
    assert_eq!(
        r.unknown_upstream,
        [("lonely".to_string(), "nowhere".to_string())]
    );
    assert_eq!(r.unreadable, 1, "acme-broken has a string cost");
    // Pinned and unchanged files are not rewritten.
    let mut names: Vec<&str> = out.edited.iter().map(|(n, _)| n.as_str()).collect();
    names.sort();
    assert_eq!(names, ["acme.toml", "hostco.toml"]);
}

#[test]
fn edits_keep_comments_and_validate() {
    let out = run(&Options::new("2026-12-25"));
    let acme = edited(&out, "acme.toml");
    // Header comments, inline comments and the pin comment survive.
    assert!(acme.starts_with("# verified: 2026-12-01 https://acme.example/pricing\n"));
    assert!(
        acme.contains("input_per_mtok = 1.2   # standard tier\n"),
        "{acme}"
    );
    assert!(acme.contains("# model-radar: pinned\n[[models]]\nid = \"acme-pinned\""));
    // Guarded values are untouched.
    assert!(acme.contains("output_per_mtok = 4.0\n"));
    assert!(acme.contains("cache_read_per_mtok = 0.10\n"));
    assert!(acme.contains("context = 200000\nmax_output = 32000\n"));
    // The new model is appended last, marked unverified.
    let tail = acme
        .split("# from models.dev 2026-12-25, unverified\n")
        .nth(1)
        .expect("marker");
    assert!(
        tail.starts_with("[[models]]\nid = \"acme-next\"\nname = \"Acme Next\"\n"),
        "{tail}"
    );
    assert!(tail
        .contains("caps = [\"tools\", \"vision\", \"streaming\", \"thinking\", \"prompt_cache\"]"));

    let p = Registry::parse_provider("acme.toml", acme).expect("still valid");
    let next = p.model("acme-next").expect("added");
    assert_eq!(next.context, 400_000);
    assert_eq!(next.max_output, Some(64_000));
    assert_eq!(next.input_per_mtok, 2.5);
    assert_eq!(next.cache_write_per_mtok, Some(3.125));
    let large = p.model("acme-large").expect("kept");
    assert_eq!(large.input_per_mtok, 1.2);
    assert_eq!(large.aliases, ["acme-large-2026"]);
    assert_eq!(
        p.model("acme-small").expect("never deleted").context,
        32_000
    );
    assert_eq!(p.model("acme-pinned").expect("pinned").output_per_mtok, 1.0);

    let host = edited(&out, "hostco.toml");
    let hp = Registry::parse_provider("hostco.toml", host).expect("valid");
    assert_eq!(
        hp.models.len(),
        1,
        "report-only providers get no new models"
    );
    assert_eq!(hp.models[0].input_per_mtok, 0.25);
}

#[test]
fn caps_defer_extra_changes() {
    let mut opts = Options::new("2026-12-25");
    opts.max_changes = 2;
    let out = run(&opts);
    assert_eq!(out.report.applied.len(), 2);
    // Prices go first.
    assert!(out
        .report
        .applied
        .iter()
        .all(|c| matches!(c.kind, ChangeKind::Price { .. })));
    assert_eq!(out.report.deferred.len(), 3);

    let mut opts = Options::new("2026-12-25");
    opts.max_new_per_provider = 0;
    let out = run(&opts);
    assert_eq!(ids(&out.report.deferred), ["acme/acme-next/new"]);
}

#[test]
fn ratio_and_recency_are_configurable() {
    let mut opts = Options::new("2026-12-25");
    opts.max_ratio = 20.0;
    let out = run(&opts);
    assert!(ids(&out.report.applied).contains(&"acme/acme-large/output_per_mtok".to_string()));
    // Drops to 0 are never applied, whatever the ratio.
    assert!(
        ids(&out.report.needs_check).contains(&"acme/acme-large/cache_read_per_mtok".to_string())
    );

    // A year later, acme-next is no longer "new".
    let out = run(&Options::new("2027-12-25"));
    assert!(!ids(&out.report.applied).contains(&"acme/acme-next/new".to_string()));
}

#[test]
fn ignore_models_and_ignore_policy() {
    let src = fixture("mapping.toml").replace(
        "acme = { upstream = \"acme-upstream\", new_models = \"add\" }",
        "acme = { upstream = \"acme-upstream\", new_models = \"add\", ignore_models = [\"acme-n*\"] }",
    );
    let m = Mapping::parse(&src).expect("mapping");
    let out = radar::run(
        &fixture("api.json"),
        &files(),
        &m,
        &Options::new("2026-12-25"),
    )
    .expect("run");
    assert!(!ids(&out.report.applied).contains(&"acme/acme-next/new".to_string()));

    let src = fixture("mapping.toml").replace(
        "hostco = { upstream = \"hostco\" }",
        "hostco = { upstream = \"hostco\", new_models = \"ignore\" }",
    );
    let m = Mapping::parse(&src).expect("mapping");
    let out = radar::run(
        &fixture("api.json"),
        &files(),
        &m,
        &Options::new("2026-12-25"),
    )
    .expect("run");
    assert!(!out.report.new_reported.contains_key("hostco"));
}

#[test]
fn summary_lists_every_section_with_links() {
    let opts = Options::new("2026-12-25");
    let out = run(&opts);
    let md = radar::summary_markdown(&out.report, &opts);
    for want in [
        "## Model radar 2026-12-25",
        "### Needs check (not applied)",
        "changes 10.0x (limit 5x)",
        "drops to 0",
        "### Price and limit updates (applied)",
        "`input_per_mtok` $1 → $1.2",
        "### New models (applied, marked `unverified`)",
        "https://github.com/sst/models.dev/blob/HEAD/providers/acme-upstream/models/ACME-LARGE-2026.toml",
        "[provider](https://acme.example/pricing)",
        "`hostco`: `vendor/model-b`",
        "`acme`: `acme-small`",
        "`lonely` → `nowhere`",
        "Pinned",
    ] {
        assert!(md.contains(want), "missing {want:?} in\n{md}");
    }
}

#[test]
fn bad_input_is_an_error() {
    let m = mapping();
    let opts = Options::new("2026-12-25");
    assert!(radar::run("not json", &files(), &m, &opts).is_err());
    assert!(radar::run("{}", &files(), &m, &opts).is_err());
    assert!(radar::run(
        &fixture("api.json"),
        &files(),
        &m,
        &Options::new("25/12/2026")
    )
    .is_err());
}

#[test]
fn no_changes_means_no_edits() {
    // Our files compared with themselves: build a source from the fixture providers.
    // Rounding-sized differences (0.03% price, 2.4% context) are ignored, not proposed.
    let src = r#"{"hostco": {"models": {"vendor/model-a": {"cost": {"input": 0.2999, "output": 0.6}, "limit": {"context": 102400}}}}}"#;
    let m = Mapping::parse("[providers]\nhostco = { upstream = \"hostco\" }\n").expect("mapping");
    let out = radar::run(src, &files(), &m, &Options::new("2026-12-25")).expect("run");
    assert!(out.edited.is_empty());
    assert!(!out.report.has_edits());
    assert_eq!(out.report.minor, 2);
}
