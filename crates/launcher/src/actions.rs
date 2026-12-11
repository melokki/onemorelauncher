//! Snapshot action targets so selection changes cannot redirect an invocation.
use oml_plugin_sdk::{presentation::{ActionIcon, DetailField, Icon}, protocol::SearchResult};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub enum Target {
    Application(PathBuf),
    Plugin { generation: u64, result: String, action: String },
    CopyPath(PathBuf),
    Filter { generation: u64, id: String, option: String },
    Details { generation: u64 },
}

pub struct Palette {
    pub token: u64,
    pub title: String,
    pub preview: Option<String>,
    pub fields: Vec<DetailField>,
    action_icons: Vec<ActionIcon>,
    pub choices: Vec<(String, Target)>,
    pub selected: usize,
    pub applied_filter: Option<usize>,
    pub kind: PaletteKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteKind { Actions, Filter, Details }

impl PaletteKind {
    /// Keep rich lists mounted while choosing an action or a filter.
    pub fn overlays_schedule(self) -> bool {
        matches!(self, Self::Actions | Self::Filter)
    }
}

impl Palette {
    pub fn application(token: u64, title: String, path: PathBuf) -> Self {
        Self { token, title, preview: Some(path.display().to_string()), fields: Vec::new(), action_icons: Vec::new(), selected: 0, applied_filter: None, kind: PaletteKind::Actions,
            choices: vec![("Open application".into(), Target::Application(path.clone())), ("Copy application path".into(), Target::CopyPath(path))] }
    }
    pub fn plugin(token: u64, generation: u64, item: &SearchResult) -> Self {
        Self { token, title: item.title.clone(), preview: item.preview.clone(), fields: Vec::new(), action_icons: Vec::new(), selected: 0, applied_filter: None, kind: PaletteKind::Actions,
            choices: item.actions.iter().map(|action| (action.label.clone(), Target::Plugin { generation, result: item.id.clone(), action: action.id.clone() })).collect() }
    }
    pub fn with_fields(mut self, list: Option<&oml_plugin_sdk::presentation::ListPresentation>, id: &str) -> Self {
        if let Some(detail) = list.and_then(|list| list.details.iter().find(|detail| detail.result_id == id)) {
            self.fields = detail.fields.clone();
            self.action_icons = detail.action_icons.clone();
        }
        self
    }
    pub fn action_icon(&self, index: usize) -> Option<Icon> {
        match &self.choices.get(index)?.1 {
            Target::Plugin { action, .. } => self.action_icons.iter().find(|entry| &entry.action_id == action).map(|entry| entry.icon),
            Target::Details { .. } => Some(Icon::Info),
            Target::Application(_) | Target::CopyPath(_) | Target::Filter { .. } => None,
        }
    }
    pub fn with_details(mut self, generation: u64) -> Self {
        if self.preview.as_ref().is_some_and(|value| !value.trim().is_empty()) {
            self.choices.push(("View details".into(), Target::Details { generation }));
        }
        self
    }
    pub fn filter(token: u64, generation: u64, filter: &oml_plugin_sdk::presentation::Filter) -> Self {
        let selected = filter.options.iter().position(|option| option.id == filter.selected).unwrap_or(0);
        Self { token, title: filter.label.clone(), preview: None, fields: Vec::new(), action_icons: Vec::new(), kind: PaletteKind::Filter,
            selected, applied_filter: Some(selected),
            choices: filter.options.iter().map(|option| (option.label.clone(), Target::Filter {
                generation, id: filter.id.clone(), option: option.id.clone(),
            })).collect() }
    }
    pub fn show_details(&mut self) {
        self.kind = PaletteKind::Details;
        self.applied_filter = None;
        self.choices.retain(|(_, target)| !matches!(target, Target::Details { .. }));
        self.selected = 0;
    }
    pub fn move_selection(&mut self, delta: i32) {
        self.selected = self.selected.saturating_add_signed(delta as isize).min(self.choices.len().saturating_sub(1));
    }
    pub fn target(&self, token: u64, index: usize) -> Option<Target> {
        if token != self.token { return None; }
        self.choices.get(index).map(|(_, target)| target.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oml_plugin_sdk::protocol::Action;
    #[test]
    fn filter_keeps_applied_choice_separate_from_keyboard_selection() {
        use oml_plugin_sdk::presentation::{Filter, FilterOption};
        let filter = Filter { id: "calendar".into(), label: "Calendar".into(), selected: "work".into(), options: vec![
            FilterOption { id: "all".into(), label: "All calendars".into() },
            FilterOption { id: "work".into(), label: "Work".into() },
        ] };
        let mut palette = Palette::filter(9, 42, &filter);
        assert_eq!(palette.selected, 1);
        palette.move_selection(-1);
        assert_eq!(palette.selected, 0);
        assert_eq!(palette.applied_filter, Some(1));
        assert!(matches!(palette.target(9, 0), Some(Target::Filter { generation: 42, option, .. }) if option == "all"));
        assert!(palette.target(8, 0).is_none());
        assert!(PaletteKind::Actions.overlays_schedule());
        assert!(PaletteKind::Filter.overlays_schedule());
        assert!(!PaletteKind::Details.overlays_schedule());
    }

    #[test]
    fn secondary_action_is_bound_to_original_result_and_generation() {
        let item = SearchResult { id: "result".into(), title: "Result".into(), subtitle: None, preview: Some("preview".into()), actions: vec![Action { id: "first".into(), label: "First".into() }, Action { id: "second".into(), label: "Second".into() }] };
        let mut palette = Palette::plugin(7, 42, &item);
        palette.move_selection(1);
        assert!(matches!(palette.target(7, palette.selected), Some(Target::Plugin { generation: 42, result, action }) if result == "result" && action == "second"));
        assert!(palette.target(6, 1).is_none());
        assert!(palette.target(7, 9).is_none());
        palette.move_selection(100);
        assert_eq!(palette.selected, 1);
    }
}
