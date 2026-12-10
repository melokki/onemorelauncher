//! UI-independent application catalogue, filtering and selection.
use std::{cmp::Reverse, ops::Range, path::PathBuf};
use nucleo_matcher::{Config, Matcher, Utf32Str, pattern::{AtomKind, CaseMatching, Normalization, Pattern}};
use unicode_segmentation::UnicodeSegmentation;

mod usage;
pub use usage::UsageHistory;

pub const VISIBLE_RESULTS: usize = 6;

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

#[derive(Debug)]
struct Match {
    catalogue_index: usize,
    indices: Vec<u32>,
}

#[derive(Default)]
pub struct Search {
    query: String,
    catalogue: Vec<IndexedApplication>,
    results: Vec<Match>,
    matcher: Option<Matcher>,
    selected: Option<usize>,
    usage: UsageHistory,
    ranking_disabled: bool,
}

impl Search {
    pub fn replace_catalogue(&mut self, applications: Vec<Application>) {
        let previous = self.selected().map(|app| app.path.clone());
        self.catalogue = applications.into_iter().map(|mut app| {
            app.name = app.name.replace(['\n', '\r', '\t'], " ");
            let name = app.name.to_lowercase();
            let searchable = format!("{} {} {}", name, app.description, app.keywords).to_lowercase();
            IndexedApplication { app, name, searchable }
        }).collect();
        self.catalogue.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.app.path.cmp(&b.app.path)));
        self.refilter();
        if let Some(path) = previous
            && let Some(index) = self.results.iter().position(|result| self.catalogue[result.catalogue_index].app.path == path)
        {
            self.selected = Some(index);
        }
    }

    pub fn query(&self) -> &str { &self.query }
    pub fn result_count(&self) -> usize { self.results.len() }
    pub fn catalogue_count(&self) -> usize { self.catalogue.len() }
    pub fn selected_index(&self) -> Option<usize> { self.selected }
    pub fn result(&self, index: usize) -> Option<&Application> {
        self.results.get(index).map(|result| &self.catalogue[result.catalogue_index].app)
    }
    pub fn selected(&self) -> Option<&Application> { self.selected.and_then(|i| self.result(i)) }

    pub fn set_query(&mut self, query: String) {
        self.query = query;
        self.refilter();
    }

    pub fn match_indices(&self, index: usize) -> &[u32] {
        self.results.get(index).map_or(&[], |result| result.indices.as_slice())
    }

    pub fn with_usage(usage: UsageHistory) -> Self { Self { usage, ..Self::default() } }
    pub fn set_personalized_ranking(&mut self, enabled: bool) {
        let disabled = !enabled;
        if self.ranking_disabled == disabled { return; }
        let previous = self.selected().map(|app| app.path.clone());
        self.ranking_disabled = disabled;
        self.refilter();
        if let Some(path) = previous
            && let Some(index) = self.results.iter().position(|result| self.catalogue[result.catalogue_index].app.path == path)
        {
            self.selected = Some(index);
        }
    }
    pub fn usage(&self) -> &UsageHistory { &self.usage }
    /// Do not reorder an already-visible selection on launch completion.
    pub fn record_launch(&mut self, path: &std::path::Path) -> bool {
        !self.ranking_disabled && self.usage.record(path, usage::unix_now())
    }
    pub fn clear_usage(&mut self) {
        self.usage = UsageHistory::default();
        self.refilter();
    }

    fn refilter(&mut self) {
        let now = usage::unix_now();
        let query = self.query.trim();
        let needle = query.to_lowercase();
        self.results.clear();
        if needle.is_empty() {
            self.results.extend((0..self.catalogue.len()).map(|catalogue_index| Match {
                catalogue_index, indices: Vec::new(),
            }));
            if !self.ranking_disabled && !self.usage.is_empty() {
                self.results.sort_by_cached_key(|result| Reverse(self.usage.score(&self.catalogue[result.catalogue_index].app.path, now)));
            }
        } else {
            // Treat user input literally, not as the matcher's query DSL.
            let pattern = Pattern::new(query, CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy);
            let matcher = self.matcher.get_or_insert_with(|| Matcher::new(Config::DEFAULT));
            let mut buffer = Vec::new();
            let mut indices = Vec::new();
            let mut ranked = Vec::new();
            for (i, entry) in self.catalogue.iter().enumerate() {
                indices.clear();
                let score = pattern.indices(Utf32Str::new(&entry.app.name, &mut buffer), matcher, &mut indices);
                let rank = if entry.name == needle { 0 }
                    else if entry.name.starts_with(&needle) { 1 }
                    else if entry.name.contains(&needle) { 2 }
                    else if score.is_some() { 3 }
                    else if needle.split_whitespace().all(|word| entry.searchable.contains(word)) { 4 }
                    else { continue };
                if score.is_none() { indices.clear(); }
                indices.sort_unstable();
                indices.dedup();
                // Usage can reorder close matches inside a tier, never across tiers.
                let relevance = score.unwrap_or(0).saturating_add(if self.ranking_disabled { 0 } else { self.usage.score(&entry.app.path, now) });
                ranked.push((rank, Reverse(relevance), i, indices.clone()));
            }
            ranked.sort_unstable_by_key(|(rank, score, i, _)| (*rank, *score, *i));
            self.results.extend(ranked.into_iter().map(|(_, _, catalogue_index, indices)| Match { catalogue_index, indices }));
        }
        self.selected = (!self.results.is_empty()).then_some(0);
    }

    /// Wheel navigation clamps at the ends instead of wrapping like the arrow keys.
    pub fn scroll_rows(&mut self, rows: i32) {
        if let Some(index) = self.selected {
            self.selected = Some(index.saturating_add_signed(rows as isize).min(self.results.len() - 1));
        }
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

/// Split a name into contiguous highlighted and ordinary runs without splitting graphemes.
/// Nucleo uses grapheme indices for non-ASCII input. Keep the display truncation in sync.
pub fn highlighted_name(name: &str, indices: &[u32], limit: usize) -> Vec<(String, bool)> {
    let mut parts: Vec<(String, bool)> = Vec::new();
    let mut graphemes = name.graphemes(true);
    for (index, grapheme) in graphemes.by_ref().take(limit).enumerate() {
        let matched = indices.binary_search(&(index as u32)).is_ok();
        if let Some((part, previous)) = parts.last_mut() && *previous == matched {
            part.push_str(grapheme);
        } else {
            parts.push((grapheme.to_owned(), matched));
        }
    }
    if graphemes.next().is_some() { parts.push(("…".into(), false)); }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, description: &str) -> Application {
        Application { name: name.into(), description: description.into(), keywords: String::new(), path: PathBuf::from(format!("/{name}")) }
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
    fn blank_query_prefers_used_apps_but_exact_match_still_wins() {
        let mut search = search();
        assert!(search.record_launch(std::path::Path::new("/Zed")));
        assert!(search.record_launch(std::path::Path::new("/Firefox Developer Edition")));
        assert!(search.record_launch(std::path::Path::new("/Zed")));
        search.reset();
        assert_eq!(search.selected().unwrap().name, "Zed");
        search.set_query("Firefox".into());
        assert_eq!(search.selected().unwrap().name, "Firefox");
        search.clear_usage();
        search.reset();
        assert_eq!(search.selected().unwrap().name, "Firefox");
    }
    #[test]
    fn disabled_personalization_retains_history_but_neither_ranks_nor_records() {
        let mut search = search();
        assert!(search.record_launch(std::path::Path::new("/Zed")));
        search.reset();
        assert_eq!(search.selected().unwrap().name, "Zed");
        search.set_personalized_ranking(false);
        search.reset();
        assert_eq!(search.selected().unwrap().name, "Firefox");
        assert!(!search.record_launch(std::path::Path::new("/Ghostty")));
        assert_eq!(search.usage().len(), 1);
        search.set_personalized_ranking(true);
        search.reset();
        assert_eq!(search.selected().unwrap().name, "Zed");
    }
    #[test]
    fn usage_breaks_equal_prefix_scores_and_does_not_change_live_selection() {
        let mut search = Search::default();
        search.replace_catalogue(vec![app("App Alpha", ""), app("App Bravo", "")]);
        search.set_query("app".into());
        assert_eq!(search.selected().unwrap().name, "App Alpha");
        for _ in 0..10 { assert!(search.record_launch(std::path::Path::new("/App Bravo"))); }
        assert_eq!(search.selected().unwrap().name, "App Alpha");
        search.set_query("app".into());
        assert_eq!(search.selected().unwrap().name, "App Bravo");
    }
    #[test]
    fn fuzzy_name_matches_and_highlights() {
        let mut search = search();
        search.set_query("gsty".into());
        assert_eq!(search.selected().unwrap().name, "Ghostty");
        let parts = highlighted_name("Ghostty", search.match_indices(0), 34);
        assert_eq!(parts.iter().map(|(part, _)| part.as_str()).collect::<String>(), "Ghostty");
        assert_eq!(parts.iter().filter(|(_, matched)| *matched).map(|(part, _)| part.as_str()).collect::<String>().to_lowercase(), "gsty");
    }
    #[test]
    fn highlights_keep_combining_marks_and_truncate() {
        assert_eq!(highlighted_name("e\u{301}cole", &[0], 2), vec![("e\u{301}".into(), true), ("c".into(), false), ("…".into(), false)]);
    }
    #[test]
    fn scrolling_clamps_without_wrapping() {
        let mut search = search();
        search.scroll_rows(-10);
        assert_eq!(search.selected_index(), Some(0));
        search.scroll_rows(100);
        assert_eq!(search.selected_index(), Some(3));
        search.scroll_rows(-2);
        assert_eq!(search.selected_index(), Some(1));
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

#[cfg(feature = "dev-tools")]
pub mod benchmark;
