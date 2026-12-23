//! Session stickiness (ADR-014): keep a conversation on the account + model that
//! served its previous turn so provider prompt caches keep hitting.
//!
//! Only opaque session hashes are stored (computed by the caller); never prompt text.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// `[router.sticky]` in `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StickyConfig {
    /// Prefer the previous turn's account + model for follow-up requests.
    pub enabled: bool,
    /// Sliding lifetime of a session entry, in seconds (renewed on every hit).
    pub ttl_secs: u64,
    /// Most sessions remembered; the least recently used are evicted first.
    pub max_sessions: usize,
}

impl Default for StickyConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            ttl_secs: 3600,
            max_sessions: 10_000,
        }
    }
}

impl StickyConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub(crate) fn ttl(&self) -> Duration {
        Duration::from_secs(self.ttl_secs.max(1))
    }
}

/// Where a session was last served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StickyTarget {
    pub provider: String,
    pub model: String,
    pub account_id: String,
}

#[derive(Debug)]
struct Entry {
    target: StickyTarget,
    last_used: Instant,
}

/// In-memory LRU with a sliding TTL.
#[derive(Debug, Default)]
pub(crate) struct StickyCache {
    map: HashMap<String, Entry>,
}

impl StickyCache {
    /// The live target for `session`, if any (expired entries are dropped).
    pub(crate) fn get(
        &mut self,
        session: &str,
        ttl: Duration,
        now: Instant,
    ) -> Option<StickyTarget> {
        let fresh = self
            .map
            .get(session)
            .is_some_and(|e| now.saturating_duration_since(e.last_used) < ttl);
        if !fresh {
            self.map.remove(session);
            return None;
        }
        self.map.get(session).map(|e| e.target.clone())
    }

    pub(crate) fn put(&mut self, session: &str, target: StickyTarget, cap: usize, now: Instant) {
        let cap = cap.max(1);
        if !self.map.contains_key(session) && self.map.len() >= cap {
            // Evict the least recently used ~10% in one pass (amortised O(1) per insert).
            let mut ages: Vec<(Instant, String)> = self
                .map
                .iter()
                .map(|(k, e)| (e.last_used, k.clone()))
                .collect();
            ages.sort();
            let n = (cap / 10).max(1).min(ages.len());
            for (_, k) in ages.into_iter().take(n) {
                self.map.remove(&k);
            }
        }
        self.map.insert(
            session.to_string(),
            Entry {
                target,
                last_used: now,
            },
        );
    }

    pub(crate) fn remove(&mut self, session: &str) {
        self.map.remove(session);
    }

    /// Drop every entry that points at an account no longer configured.
    pub(crate) fn retain_accounts(&mut self, ids: &std::collections::HashSet<&str>) {
        self.map
            .retain(|_, e| ids.contains(e.target.account_id.as_str()));
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(acct: &str) -> StickyTarget {
        StickyTarget {
            provider: "p".into(),
            model: "m".into(),
            account_id: acct.into(),
        }
    }

    #[test]
    fn ttl_expires_and_hits_renew_only_on_put() {
        let mut c = StickyCache::default();
        let now = Instant::now();
        let ttl = Duration::from_secs(10);
        c.put("s", t("a"), 10, now);
        assert_eq!(c.get("s", ttl, now + Duration::from_secs(9)), Some(t("a")));
        assert_eq!(c.get("s", ttl, now + Duration::from_secs(10)), None);
        assert_eq!(c.len(), 0);
    }

    #[test]
    fn lru_evicts_oldest() {
        let mut c = StickyCache::default();
        let now = Instant::now();
        for i in 0..3 {
            c.put(&format!("s{i}"), t("a"), 3, now + Duration::from_secs(i));
        }
        c.put("s3", t("a"), 3, now + Duration::from_secs(5));
        assert_eq!(c.len(), 3);
        let ttl = Duration::from_secs(100);
        assert!(c.get("s0", ttl, now).is_none());
        assert!(c.get("s3", ttl, now + Duration::from_secs(5)).is_some());
    }
}
