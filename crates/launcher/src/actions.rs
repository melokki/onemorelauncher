//! Snapshot action targets so selection changes cannot redirect an invocation.
use oml_plugin_sdk::protocol::SearchResult;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub enum Target {
    Application(PathBuf),
    Plugin { generation: u64, result: String, action: String },
    CopyPath(PathBuf),
}

pub struct Palette {
    pub token: u64,
    pub title: String,
    pub preview: Option<String>,
    pub choices: Vec<(String, Target)>,
    pub selected: usize,
}

impl Palette {
    pub fn application(token: u64, title: String, path: PathBuf) -> Self {
        Self { token, title, preview: Some(path.display().to_string()), selected: 0,
            choices: vec![("Open application".into(), Target::Application(path.clone())), ("Copy application path".into(), Target::CopyPath(path))] }
    }
    pub fn plugin(token: u64, generation: u64, item: &SearchResult) -> Self {
        Self { token, title: item.title.clone(), preview: item.preview.clone(), selected: 0,
            choices: item.actions.iter().map(|action| (action.label.clone(), Target::Plugin { generation, result: item.id.clone(), action: action.id.clone() })).collect() }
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
