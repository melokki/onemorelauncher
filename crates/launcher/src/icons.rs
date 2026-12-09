//! Bounded LRU of decoded icon handles, including negative entries for missing icons.
use iced::widget::image::Handle;
use oml_platform::icons::IconPixels;
use std::{collections::VecDeque, path::{Path, PathBuf}};

pub const CACHE_LIMIT: usize = 48;

#[derive(Default)]
pub struct IconCache {
    entries: VecDeque<(PathBuf, Option<Handle>)>,
}

impl IconCache {
    pub fn get(&self, path: &Path) -> Option<&Handle> {
        self.entries.iter().find(|(key, _)| key == path).and_then(|(_, icon)| icon.as_ref())
    }

    /// Returns true for both loaded and unavailable icons, updating recency.
    pub fn touch(&mut self, path: &Path) -> bool {
        let Some(index) = self.entries.iter().position(|(key, _)| key == path) else { return false };
        if let Some(entry) = self.entries.remove(index) { self.entries.push_back(entry); }
        true
    }

    pub fn insert(&mut self, path: PathBuf, pixels: Option<IconPixels>) {
        if let Some(index) = self.entries.iter().position(|(key, _)| *key == path) { let _ = self.entries.remove(index); }
        let handle = pixels.map(|icon| Handle::from_rgba(icon.width, icon.height, icon.rgba));
        self.entries.push_back((path, handle));
        while self.entries.len() > CACHE_LIMIT { let _ = self.entries.pop_front(); }
    }

    pub fn len(&self) -> usize { self.entries.len() }

    pub fn loaded_count(&self) -> usize {
        self.entries.iter().filter(|(_, icon)| icon.is_some()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_and_negative_entries_are_touched() {
        let mut cache = IconCache::default();
        for i in 0..CACHE_LIMIT { cache.insert(PathBuf::from(i.to_string()), None); }
        assert!(cache.touch(Path::new("0")));
        cache.insert(PathBuf::from("new"), None);
        assert_eq!(cache.len(), CACHE_LIMIT);
        assert_eq!(cache.loaded_count(), 0);
        assert!(!cache.touch(Path::new("1")));
        assert!(cache.touch(Path::new("0")));
        assert!(cache.get(Path::new("0")).is_none());
    }
}
