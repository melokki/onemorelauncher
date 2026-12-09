//! UI-independent application catalogue, filtering and selection.
use std::{ops::Range, path::PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Application {
    pub name: String,
    pub description: String,
    pub keywords: String,
    pub path: PathBuf,
}

#[derive(Debug)]
struct IndexedApplication {
    app: Application,
    name: String,
    searchable: String,
}

#[derive(Debug, Default)]
pub struct Search {
    query: String,
    catalogue: Vec<IndexedApplication>,
    results: Vec<usize>,
    selected: Option<usize>,
}

impl Search {
    pub fn replace_catalogue(&mut self, applications: Vec<Application>) {
        let previous = self.selected().map(|app| app.path.clone());
        self.catalogue = applications.into_iter().map(|app| {
            let name = app.name.to_lowercase();
            let searchable = format!("{} {} {}", name, app.description, app.keywords).to_lowercase();
            IndexedApplication { app, name, searchable }
        }).collect();
        self.catalogue.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.app.path.cmp(&b.app.path)));
        self.refilter();
        if let Some(path) = previous
            && let Some(index) = self.results.iter().position(|&i| self.catalogue[i].app.path == path)
        {
            self.selected = Some(index);
        }
    }

    pub fn query(&self) -> &str { &self.query }
    pub fn result_count(&self) -> usize { self.results.len() }
    pub fn catalogue_count(&self) -> usize { self.catalogue.len() }
    pub fn selected_index(&self) -> Option<usize> { self.selected }
    pub fn result(&self, index: usize) -> Option<&Application> {
        self.results.get(index).map(|&i| &self.catalogue[i].app)
    }
    pub fn selected(&self) -> Option<&Application> { self.selected.and_then(|i| self.result(i)) }

    pub fn set_query(&mut self, query: String) {
        self.query = query;
        self.refilter();
    }

    fn refilter(&mut self) {
        let needle = self.query.trim().to_lowercase();
        self.results.clear();
        // Exact names first, then prefixes, then other name matches, then metadata.
        let mut matches: Vec<(u8, usize)> = self.catalogue.iter().enumerate().filter_map(|(i, entry)| {
            let rank = if needle.is_empty() || entry.name == needle { 0 }
                else if entry.name.starts_with(&needle) { 1 }
                else if entry.name.contains(&needle) { 2 }
                else if needle.split_whitespace().all(|word| entry.searchable.contains(word)) { 3 }
                else { return None };
            Some((rank, i))
        }).collect();
        matches.sort_unstable();
        self.results.extend(matches.into_iter().map(|(_, i)| i));
        self.selected = (!self.results.is_empty()).then_some(0);
    }

    pub fn reset(&mut self) { self.set_query(String::new()); }
    pub fn select(&mut self, index: usize) {
        if index < self.results.len() { self.selected = Some(index); }
    }
    pub fn move_down(&mut self) {
        if let Some(index) = self.selected { self.selected = Some((index + 1) % self.results.len()); }
    }
    pub fn move_up(&mut self) {
        if let Some(index) = self.selected {
            self.selected = Some(if index == 0 { self.results.len() - 1 } else { index - 1 });
        }
    }

    /// A bounded viewport. Keep the selection visible without constructing a widget per app.
    pub fn visible_range(&self, limit: usize) -> Range<usize> {
        let count = self.results.len();
        if limit == 0 || count == 0 { return 0..0; }
        let start = self.selected.unwrap_or(0).saturating_sub(limit / 2).min(count.saturating_sub(limit));
        start..(start + limit.min(count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, description: &str) -> Application {
        Application { name: name.into(), description: description.into(), keywords: String::new(), path: PathBuf::from(name) }
    }
    fn search() -> Search {
        let mut search = Search::default();
        search.replace_catalogue(vec![app("Zed", "Code editor"), app("Firefox", "Web browser"), app("Ghostty", "Terminal"), app("Firefox Developer Edition", "Browser")]);
        search
    }
    #[test]
    fn alphabetical_and_ranked() {
        let mut search = search();
        assert_eq!(search.selected().unwrap().name, "Firefox");
        search.set_query("  FIREFOX ".into());
        assert_eq!(search.result_count(), 2);
        assert_eq!(search.selected().unwrap().name, "Firefox");
        search.set_query("code editor".into());
        assert_eq!(search.selected().unwrap().name, "Zed");
    }
    #[test]
    fn empty_navigation_is_safe() {
        let mut search = search();
        search.set_query("nothing found".into());
        search.move_down(); search.move_up(); search.select(100);
        assert!(search.selected().is_none());
        assert_eq!(search.visible_range(6), 0..0);
    }
    #[test]
    fn viewport_follows_wrapping_selection() {
        let mut search = search();
        search.move_up();
        assert_eq!(search.visible_range(2), 2..4);
        search.move_down();
        assert_eq!(search.visible_range(2), 0..2);
        search.select(2);
        assert!(search.visible_range(2).contains(&2));
        assert_eq!(search.visible_range(0), 0..0);
    }
    #[test]
    fn refresh_preserves_query_and_selection() {
        let mut search = search();
        search.set_query("firefox".into());
        search.move_down();
        search.replace_catalogue(vec![app("Firefox Developer Edition", "Browser"), app("Firefox", "Browser"), app("Zed", "Editor")]);
        assert_eq!(search.selected().unwrap().name, "Firefox Developer Edition");
        assert_eq!(search.query(), "firefox");
        search.reset();
        assert_eq!(search.result_count(), 3);
    }
}
