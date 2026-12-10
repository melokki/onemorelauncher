//! Bounded, local launch history. Only accepted launcher actions count.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path, time::{SystemTime, UNIX_EPOCH}};

pub const MAX_ENTRIES: usize = 512;
const MAX_PATH_BYTES: usize = 4096;
const MAX_LAUNCHES: u32 = 64;
const DAY: u64 = 86_400;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Usage {
    launches: u32,
    last_launch: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsageHistory {
    entries: BTreeMap<String, Usage>,
}

impl UsageHistory {
    pub fn len(&self) -> usize { self.entries.len() }
    pub fn is_empty(&self) -> bool { self.entries.is_empty() }

    /// Reject malformed or oversized history rather than silently truncating it.
    pub fn validate(&self) -> bool {
        self.entries.len() <= MAX_ENTRIES && self.entries.iter().all(|(path, usage)| {
            !path.is_empty() && path.len() <= MAX_PATH_BYTES && Path::new(path).is_absolute()
                && (1..=MAX_LAUNCHES).contains(&usage.launches)
        })
    }

    /// Non-UTF-8 paths can still be launched, but are not stored in usage history.
    pub fn record(&mut self, path: &Path, now: u64) -> bool {
        let Some(key) = path.to_str().filter(|key| path.is_absolute() && key.len() <= MAX_PATH_BYTES) else { return false; };
        if !self.entries.contains_key(key) && self.entries.len() >= MAX_ENTRIES {
            let oldest = self.entries.iter().min_by_key(|(_, entry)| entry.last_launch)
                .map(|(key, _)| key.clone());
            if let Some(oldest) = oldest { self.entries.remove(&oldest); }
        }
        let entry = self.entries.entry(key.to_owned()).or_insert(Usage { launches: 0, last_launch: now });
        entry.launches = decayed_count(*entry, now).saturating_add(1).min(MAX_LAUNCHES);
        entry.last_launch = now;
        true
    }

    /// Up to 14 recency points and 10 frequency points. Old usage naturally fades.
    /// Clock rollback is treated as age zero; a future timestamp cannot overflow.
    pub fn score(&self, path: &Path, now: u64) -> u32 {
        let Some(entry) = path.to_str().and_then(|key| self.entries.get(key)) else { return 0; };
        let age_days = now.saturating_sub(entry.last_launch) / DAY;
        let recent = 14_u64.saturating_sub(age_days * 2) as u32;
        recent + decayed_count(*entry, now).min(10)
    }
}

fn decayed_count(entry: Usage, now: u64) -> u32 {
    let weeks = (now.saturating_sub(entry.last_launch) / (7 * DAY)).min(32) as u32;
    entry.launches.checked_shr(weeks).unwrap_or(0)
}

pub(crate) fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequency_recency_and_decay() {
        let mut history = UsageHistory::default();
        let a = Path::new("/a.app");
        let b = Path::new("/b.app");
        let now = 100 * DAY;
        assert_eq!(history.score(a, now), 0);
        for _ in 0..10 { assert!(history.record(a, now)); }
        assert!(history.record(b, now));
        assert_eq!(history.score(a, now), 24);
        assert_eq!(history.score(b, now), 15);
        assert_eq!(history.score(a, now + 7 * DAY), 5);
        assert_eq!(history.score(a, now + 70 * DAY), 0);
        assert_eq!(history.score(a, now - 1), 24);
        assert!(history.record(a, now + 7 * DAY));
        assert_eq!(history.score(a, now + 7 * DAY), 20);
    }

    #[test]
    fn bounded_and_evicts_oldest() {
        let mut history = UsageHistory::default();
        for i in 0..=MAX_ENTRIES {
            assert!(history.record(Path::new(&format!("/app-{i}")), i as u64));
        }
        assert_eq!(history.len(), MAX_ENTRIES);
        assert_eq!(history.score(Path::new("/app-0"), MAX_ENTRIES as u64), 0);
        assert!(history.validate());
    }

    #[test]
    fn rejects_relative_paths_and_caps_count() {
        let mut history = UsageHistory::default();
        assert!(!history.record(Path::new("relative"), 0));
        for _ in 0..100 { assert!(history.record(Path::new("/a"), 0)); }
        assert_eq!(history.entries["/a"].launches, MAX_LAUNCHES);
        assert!(history.validate());
    }
}
