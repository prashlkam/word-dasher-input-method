//! Persistent per-word usage counts — the personalisation layer that ranks
//! frequently chosen words higher.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// In-memory usage counts, optionally backed by a JSON file.
///
/// Loading is tolerant: a missing or corrupt file yields an empty store and a
/// logged warning, never a crash. Saving is atomic (temp file + rename).
pub struct UsageStore {
    counts: HashMap<String, u32>,
    path: Option<PathBuf>,
    dirty: bool,
    last_change: Option<Instant>,
}

impl UsageStore {
    /// A store with no backing file (used in tests and as a fallback).
    pub fn in_memory() -> Self {
        Self {
            counts: HashMap::new(),
            path: None,
            dirty: false,
            last_change: None,
        }
    }

    /// Load from `path`, tolerating a missing or corrupt file.
    pub fn load(path: PathBuf) -> Self {
        let counts = match std::fs::read_to_string(&path) {
            Ok(data) => match serde_json::from_str::<HashMap<String, u32>>(&data) {
                Ok(counts) => counts,
                Err(e) => {
                    log::warn!("corrupt usage file {}: {e}; starting empty", path.display());
                    HashMap::new()
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => HashMap::new(),
            Err(e) => {
                log::warn!("cannot read {}: {e}; starting empty", path.display());
                HashMap::new()
            }
        };
        Self {
            counts,
            path: Some(path),
            dirty: false,
            last_change: None,
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn count(&self, word: &str) -> u32 {
        self.counts.get(word).copied().unwrap_or(0)
    }

    pub fn len(&self) -> usize {
        self.counts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.counts.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, u32)> {
        self.counts.iter().map(|(w, c)| (w.as_str(), *c))
    }

    /// Record one use of `word` (called when a word is committed).
    pub fn record(&mut self, word: &str) {
        *self.counts.entry(word.to_string()).or_insert(0) += 1;
        self.touch();
    }

    /// Reverse one `record` (called on undo). Removes the entry at zero so
    /// undone brand-new words disappear from ranking again.
    pub fn unrecord(&mut self, word: &str) {
        if let Some(c) = self.counts.get_mut(word) {
            *c = c.saturating_sub(1);
            if *c == 0 {
                self.counts.remove(word);
            }
            self.touch();
        }
    }

    /// Clear all history ("Reset word history" in the settings UI).
    pub fn reset(&mut self) {
        if !self.counts.is_empty() {
            self.counts.clear();
            self.touch();
        }
    }

    fn touch(&mut self) {
        self.dirty = true;
        self.last_change = Some(Instant::now());
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Atomic write: serialize to a sibling temp file, then rename over the
    /// target so a crash mid-write can never corrupt the store.
    pub fn save(&mut self) -> io::Result<()> {
        let Some(path) = &self.path else {
            self.dirty = false;
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let data = serde_json::to_string_pretty(&self.counts).map_err(io::Error::other)?;
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, path)?;
        self.dirty = false;
        Ok(())
    }

    /// Save only if dirty and the last change is at least `debounce` old.
    /// Called every frame by the app; the on-drop save catches the rest.
    pub fn save_if_quiet(&mut self, debounce: Duration) {
        if !self.dirty {
            return;
        }
        let quiet = self
            .last_change
            .map(|t| t.elapsed() >= debounce)
            .unwrap_or(true);
        if quiet {
            if let Err(e) = self.save() {
                log::warn!("failed to save usage store: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_and_unrecord() {
        let mut u = UsageStore::in_memory();
        u.record("hello");
        u.record("hello");
        u.record("world");
        assert_eq!(u.count("hello"), 2);
        assert_eq!(u.count("world"), 1);
        u.unrecord("world");
        assert_eq!(u.count("world"), 0);
        assert_eq!(u.len(), 1, "entry removed at zero");
        u.unrecord("never-seen"); // no-op, no panic
        assert!(u.is_dirty());
    }

    #[test]
    fn round_trip_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");
        let mut u = UsageStore::load(path.clone());
        u.record("the");
        u.record("the");
        u.record("cat");
        u.save().unwrap();
        assert!(!u.is_dirty());

        let u2 = UsageStore::load(path);
        assert_eq!(u2.count("the"), 2);
        assert_eq!(u2.count("cat"), 1);
        assert_eq!(u2.count("dog"), 0);
    }

    #[test]
    fn missing_and_corrupt_files_start_empty() {
        let dir = tempfile::tempdir().unwrap();
        let missing = UsageStore::load(dir.path().join("nope.json"));
        assert!(missing.is_empty());

        let bad = dir.path().join("bad.json");
        std::fs::write(&bad, "{ not json !!").unwrap();
        let corrupt = UsageStore::load(bad);
        assert!(corrupt.is_empty());
    }

    #[test]
    fn save_creates_parent_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/b/usage.json");
        let mut u = UsageStore::load(path.clone());
        u.record("x");
        u.save().unwrap();
        assert!(path.exists());
    }

    #[test]
    fn reset_clears_everything() {
        let mut u = UsageStore::in_memory();
        u.record("a");
        u.record("b");
        u.reset();
        assert!(u.is_empty());
    }
}
