//! Combo models (ADR-012): user-named aliases such as `my-coder` that resolve to an
//! ordered list of `provider/model` targets. Resolution reuses the profile tier
//! machinery in [`crate::Router`]; this module holds the types, validation and ordering.

use hub_registry::Registry;
use serde::{Deserialize, Serialize};

use crate::{Profile, PROFILE_PREFIX};

/// Most targets a combo may list.
pub const MAX_COMBO_TARGETS: usize = 16;
/// Largest round-robin weight.
pub const MAX_COMBO_WEIGHT: u32 = 100;

/// How a combo orders its targets for each request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ComboStrategy {
    /// Listed order; later targets only on failure.
    #[default]
    Fallback,
    /// Weighted rotation of the first target; the others follow in listed order.
    RoundRobin,
    /// Cheapest catalog price first (unknown prices last), then listed order.
    CheapestFirst,
    /// A decision model classifies the task first (ADR-017): targets of the chosen
    /// [`TargetClass`] go first, the other class follows as fallback. Without a usable
    /// decision the `hard` targets go first.
    Decision,
}

impl ComboStrategy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fallback => "fallback",
            Self::RoundRobin => "round-robin",
            Self::CheapestFirst => "cheapest-first",
            Self::Decision => "decision",
        }
    }
}

/// Task class of a [`ComboStrategy::Decision`] target (ADR-017).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Hash)]
#[serde(rename_all = "lowercase")]
pub enum TargetClass {
    /// Routine work: cheap targets.
    Easy,
    /// Demanding work: strong targets. Also the safe default.
    #[default]
    Hard,
}

impl TargetClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Easy => "easy",
            Self::Hard => "hard",
        }
    }
    pub fn other(self) -> Self {
        match self {
            Self::Easy => Self::Hard,
            Self::Hard => Self::Easy,
        }
    }
}

/// One `provider/model` target of a combo.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComboTarget {
    pub target: String,
    /// Round-robin weight (1–100). Ignored by the other strategies.
    pub weight: u32,
    /// Class for the `decision` strategy (ADR-017); `None` means `hard`. Ignored by the
    /// other strategies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<TargetClass>,
}

impl<'de> Deserialize<'de> for ComboTarget {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Plain(String),
            Full {
                target: String,
                #[serde(default = "one")]
                weight: u32,
                #[serde(default)]
                class: Option<TargetClass>,
            },
        }
        fn one() -> u32 {
            1
        }
        Ok(match Repr::deserialize(d)? {
            Repr::Plain(target) => ComboTarget {
                target,
                weight: 1,
                class: None,
            },
            Repr::Full {
                target,
                weight,
                class,
            } => ComboTarget {
                target,
                weight,
                class,
            },
        })
    }
}

impl ComboTarget {
    pub fn new(target: impl Into<String>) -> Self {
        Self {
            target: target.into(),
            weight: 1,
            class: None,
        }
    }
    /// Effective class for the `decision` strategy.
    pub fn class(&self) -> TargetClass {
        self.class.unwrap_or_default()
    }
}

/// A user-defined model name (`[[router.combos]]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Combo {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default)]
    pub strategy: ComboStrategy,
    pub targets: Vec<ComboTarget>,
}

/// Whether `name` is a syntactically valid combo name.
pub fn valid_combo_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_' | b'.')
        })
}

/// Normalise (trim, lowercase name, strip `hub/`) and validate one combo against the
/// catalog and the profile list. `others` are the remaining combos (duplicate check).
pub fn validate_combo(
    c: &mut Combo,
    registry: &Registry,
    profiles: &[Profile],
    others: &[Combo],
) -> Result<(), String> {
    let mut name = c.name.trim().to_ascii_lowercase();
    if let Some(rest) = name.strip_prefix(PROFILE_PREFIX) {
        name = rest.to_string();
    }
    c.name = name;
    c.description = c.description.trim().to_string();
    let n = &c.name;
    if !valid_combo_name(n) {
        return Err(format!(
            "combo name '{n}' must be 1-64 characters: lowercase letters, digits, '-', '_' or '.', \
             starting with a letter or digit"
        ));
    }
    if n.starts_with("hub") {
        return Err(format!(
            "combo name '{n}' must not start with 'hub' (reserved for profiles)"
        ));
    }
    if profiles.iter().any(|p| p.id.eq_ignore_ascii_case(n)) {
        return Err(format!("combo name '{n}' clashes with the profile hub/{n}"));
    }
    if registry.get(n).is_some() {
        return Err(format!("combo name '{n}' clashes with a provider id"));
    }
    if !registry.find_model(n).is_empty() {
        return Err(format!("combo name '{n}' clashes with a catalog model id"));
    }
    if others.iter().any(|o| o.name.eq_ignore_ascii_case(n)) {
        return Err(format!("a combo named '{n}' already exists"));
    }
    if c.description.chars().count() > 200 {
        return Err("combo description must be at most 200 characters".into());
    }
    if c.targets.is_empty() || c.targets.len() > MAX_COMBO_TARGETS {
        return Err(format!("combo '{n}' needs 1-{MAX_COMBO_TARGETS} targets"));
    }
    let mut seen = std::collections::HashSet::new();
    for t in c.targets.iter_mut() {
        t.target = t.target.trim().to_string();
        let target = &t.target;
        let Some((prov, model)) = target.split_once('/') else {
            return Err(format!("target '{target}' must be 'provider/model'"));
        };
        if model.trim().is_empty() {
            return Err(format!("target '{target}' has no model"));
        }
        let Some(p) = registry.get(prov) else {
            return Err(format!("target '{target}': unknown provider '{prov}'"));
        };
        if p.model(model).is_none() && !p.open_catalog {
            return Err(format!(
                "target '{target}': model '{model}' is not in the {} catalog",
                p.name
            ));
        }
        if !seen.insert(target.to_ascii_lowercase()) {
            return Err(format!("combo '{n}' lists '{target}' twice"));
        }
        if !(1..=MAX_COMBO_WEIGHT).contains(&t.weight) {
            return Err(format!(
                "target '{target}': weight must be 1-{MAX_COMBO_WEIGHT}"
            ));
        }
    }
    if c.strategy == ComboStrategy::Decision {
        for class in [TargetClass::Easy, TargetClass::Hard] {
            if !c.targets.iter().any(|t| t.class() == class) {
                return Err(format!(
                    "combo '{n}' uses the decision strategy and needs at least one '{}' target \
                     (set class = \"easy\" or \"hard\" on each target)",
                    class.as_str()
                ));
            }
        }
    }
    Ok(())
}

/// Validate a whole combo list (normalising each entry).
pub fn validate_combos(
    combos: &mut [Combo],
    registry: &Registry,
    profiles: &[Profile],
) -> Result<(), String> {
    for i in 0..combos.len() {
        let (before, rest) = combos.split_at_mut(i);
        validate_combo(&mut rest[0], registry, profiles, before)?;
    }
    Ok(())
}

/// Find the combo a client model name refers to (`my-coder` or `hub/my-coder`,
/// case-insensitive).
pub fn find_combo<'a>(combos: &'a [Combo], name: &str) -> Option<&'a Combo> {
    let lower = name.trim().to_ascii_lowercase();
    let bare = lower.strip_prefix(PROFILE_PREFIX).unwrap_or(&lower);
    combos.iter().find(|c| c.name.eq_ignore_ascii_case(bare))
}

/// `*`/`?` glob, case-insensitive (same rules as hub-key allowlists).
pub fn allow_glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.trim().to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Whether an allowlist names this combo exactly (an explicit grant of all its targets).
pub fn explicitly_granted(allow: &[String], combo: &str) -> bool {
    allow.iter().any(|a| {
        let a = a.trim().to_ascii_lowercase();
        let a = a.strip_prefix(PROFILE_PREFIX).unwrap_or(&a);
        a == combo.to_ascii_lowercase()
    })
}

/// Target order for one request. `counter` is the combo's round-robin counter (read
/// and advanced only for [`ComboStrategy::RoundRobin`]).
pub(crate) fn ordered_targets(c: &Combo, registry: &Registry, counter: &mut u64) -> Vec<String> {
    let mut list: Vec<String> = c.targets.iter().map(|t| t.target.clone()).collect();
    match c.strategy {
        ComboStrategy::Fallback => {}
        ComboStrategy::RoundRobin => {
            let total: u64 = c.targets.iter().map(|t| u64::from(t.weight.max(1))).sum();
            if total > 0 {
                let mut pick = *counter % total;
                *counter = counter.wrapping_add(1);
                let mut idx = 0;
                for (i, t) in c.targets.iter().enumerate() {
                    let w = u64::from(t.weight.max(1));
                    if pick < w {
                        idx = i;
                        break;
                    }
                    pick -= w;
                }
                let first = list.remove(idx);
                list.insert(0, first);
            }
        }
        ComboStrategy::CheapestFirst => {
            let price = |t: &str| -> f64 {
                t.split_once('/')
                    .and_then(|(p, m)| registry.get(p).and_then(|p| p.model(m)))
                    .map(|m| m.input_per_mtok + m.output_per_mtok)
                    .filter(|v| v.is_finite())
                    .unwrap_or(f64::INFINITY)
            };
            // Stable: equal prices keep listed order.
            list.sort_by(|a, b| price(a).total_cmp(&price(b)));
        }
        // Grouped by class in the router (`decision_groups`); listed order here.
        ComboStrategy::Decision => {}
    }
    list
}

/// `decision` strategy: the targets of `first`, then those of the other class, each in
/// listed order (ADR-017).
pub(crate) fn decision_split(c: &Combo, first: TargetClass) -> [(TargetClass, Vec<String>); 2] {
    let of = |class: TargetClass| -> Vec<String> {
        c.targets
            .iter()
            .filter(|t| t.class() == class)
            .map(|t| t.target.clone())
            .collect()
    };
    [(first, of(first)), (first.other(), of(first.other()))]
}
