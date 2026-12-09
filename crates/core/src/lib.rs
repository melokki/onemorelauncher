//! UI-independent search and selection state. Batch 1 uses fixture data only.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Application,
    Command,
}

impl Kind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Application => "Application",
            Self::Command => "Command",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub name: &'static str,
    pub description: &'static str,
    pub kind: Kind,
}

const FIXTURES: [Entry; 6] = [
    Entry { name: "Ghostty", description: "Terminal", kind: Kind::Application },
    Entry { name: "Zed", description: "Code editor", kind: Kind::Application },
    Entry { name: "Firefox", description: "Web browser", kind: Kind::Application },
    Entry { name: "Calculator", description: "Evaluate an expression", kind: Kind::Command },
    Entry { name: "Clipboard History", description: "Find copied text", kind: Kind::Command },
    Entry { name: "Settings", description: "Configure the launcher", kind: Kind::Command },
];

#[derive(Debug)]
pub struct Search {
    query: String,
    results: Vec<Entry>,
    selected: Option<usize>,
}

impl Default for Search {
    fn default() -> Self {
        let mut search = Self { query: String::new(), results: Vec::new(), selected: None };
        search.set_query(String::new());
        search
    }
}

impl Search {
    pub fn query(&self) -> &str { &self.query }
    pub fn results(&self) -> &[Entry] { &self.results }
    pub fn selected_index(&self) -> Option<usize> { self.selected }
    pub fn selected(&self) -> Option<Entry> { self.selected.and_then(|i| self.results.get(i)).copied() }

    pub fn set_query(&mut self, query: String) {
        self.query = query;
        let needle = self.query.trim().to_lowercase();
        self.results.clear();
        self.results.extend(FIXTURES.iter().copied().filter(|entry| {
            needle.is_empty() || entry.name.to_lowercase().contains(&needle)
                || entry.description.to_lowercase().contains(&needle)
                || entry.kind.label().to_lowercase().contains(&needle)
        }));
        self.selected = (!self.results.is_empty()).then_some(0);
    }

    pub fn reset(&mut self) { self.set_query(String::new()); }

    pub fn select(&mut self, index: usize) {
        if index < self.results.len() { self.selected = Some(index); }
    }

    pub fn move_down(&mut self) {
        if let Some(index) = self.selected {
            self.selected = Some((index + 1) % self.results.len());
        }
    }

    pub fn move_up(&mut self) {
        if let Some(index) = self.selected {
            self.selected = Some(if index == 0 { self.results.len() - 1 } else { index - 1 });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_with_first_fixture_selected() {
        let search = Search::default();
        assert_eq!(search.results().len(), 6);
        assert_eq!(search.selected().unwrap().name, "Ghostty");
    }

    #[test]
    fn matches_case_insensitively_and_trims() {
        let mut search = Search::default();
        search.set_query("  BROWSER ".into());
        assert_eq!(search.results().len(), 1);
        assert_eq!(search.selected().unwrap().name, "Firefox");
    }

    #[test]
    fn empty_results_are_safe() {
        let mut search = Search::default();
        search.set_query("no such item".into());
        search.move_down();
        search.move_up();
        search.select(100);
        assert!(search.selected().is_none());
        assert!(search.results().is_empty());
    }

    #[test]
    fn navigation_wraps_in_both_directions() {
        let mut search = Search::default();
        search.move_up();
        assert_eq!(search.selected_index(), Some(5));
        search.move_down();
        assert_eq!(search.selected_index(), Some(0));
        search.select(3);
        search.move_up();
        assert_eq!(search.selected_index(), Some(2));
    }

    #[test]
    fn query_change_and_reset_restore_selection() {
        let mut search = Search::default();
        search.select(5);
        search.set_query("command".into());
        assert_eq!(search.selected_index(), Some(0));
        assert_eq!(search.results().len(), 3);
        search.reset();
        assert_eq!(search.query(), "");
        assert_eq!(search.results().len(), 6);
    }
}
