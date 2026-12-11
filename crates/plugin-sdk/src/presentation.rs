//! Host-rendered, bounded presentation metadata for a query's existing results.
//! No executable UI, styling code, URLs, or extra action authority.
use crate::{manifest::valid_id, protocol::SearchResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const MAX_GROUPS: usize = 64;
pub const MAX_ACCESSORIES: usize = 4;
pub const MAX_FILTERS: usize = 4;
pub const MAX_FILTER_OPTIONS: usize = 64;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ListPresentation {
    pub search_placeholder: Option<String>,
    pub summary: Option<Summary>,
    pub groups: Vec<Group>,
    pub rows: Vec<RowPresentation>,
    pub filters: Vec<Filter>,
    /// A non-searchable status screen with at most one explicit action.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<StatusKind>,
    /// Optional initial selection, scoped to this result batch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred_result: Option<String>,
    /// Results whose default activation opens host-rendered preview details.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub details_on_activate: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<ResultDetails>,
    /// Read-only metadata returned by an explicit settings-mode query.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings_info: Option<SettingsInfo>,
    /// A compact, non-searchable grid of existing result targets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid: Option<GridPresentation>,
    /// A nested search within the current command. The prefix stays out of
    /// the editable field; Back replaces the query with the parent query.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub navigation: Option<QueryNavigation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryNavigation {
    pub prefix: String,
    pub back_query: String,
}

impl QueryNavigation {
    pub fn matches_query(&self, query: &str) -> bool {
        query.starts_with(&self.prefix)
    }
}

/// Row-major grid; empty cells are decorative and never selectable. All
/// controls and selectable cells reference the already validated result batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridPresentation {
    pub columns: u8,
    pub headings: Vec<String>,
    /// Optional non-selectable row labels (e.g. ISO week numbers).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub row_headings: Vec<String>,
    pub cells: Vec<GridCell>,
    #[serde(default)]
    pub controls: Vec<GridControl>,
    /// A read-only contextual panel; selecting cells does not invoke actions.
    #[serde(default, skip_serializing_if = "is_false")]
    pub split_preview: bool,
    /// Opt in to a host-rendered Gregorian date picker. The next query is
    /// YYYY-MM-DD in the same command; this grants no action authority.
    /// Seven-column date grids use numeric day labels for cross-month arrows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_jump: Option<GridDateJump>,
    /// A shared status panel when cell previews are unavailable. The optional
    /// recovery button references one existing result, never a cell or control.
    /// A recovery action returning Done allows the host to refresh this grid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<GridRecovery>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridRecovery {
    pub title: String,
    pub message: String,
    pub result_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridDateJump {
    pub year: u32,
    pub month: u32,
}


#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridCell {
    pub label: String,
    pub result_id: Option<String>,
    #[serde(default)]
    pub tone: Tone,
    #[serde(default)]
    pub highlighted: bool,
    #[serde(default)]
    pub markers: Vec<[u8; 3]>,
    /// None means preview data is unavailable, not that the cell has no events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<GridPreview>,
}

fn is_false(value: &bool) -> bool { !*value }

pub const MAX_GRID_PREVIEW_ROWS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridPreview {
    pub total: u32,
    pub summary: String,
    pub rows: Vec<GridPreviewRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridPreviewRow {
    pub title: String,
    pub subtitle: String,
    pub marker_rgb: [u8; 3],
}


#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GridControlKind { Previous, Next, PreviousLarge, NextLarge, Reset }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridControl {
    pub kind: GridControlKind,
    pub result_id: String,
}

impl GridPresentation {
    fn validate(&self, items: &[SearchResult], preferred: Option<&str>) -> Result<(), &'static str> {
        let columns = usize::from(self.columns);
        if !(1..=7).contains(&columns) || self.cells.is_empty()
            || self.cells.len() > columns * 6 || !self.cells.len().is_multiple_of(columns)
            || (!self.headings.is_empty() && self.headings.len() != columns)
            || self.headings.iter().any(|label| !text(label, 12)) || self.controls.len() > 5
            || (!self.row_headings.is_empty() && self.row_headings.len() != self.cells.len() / columns)
            || self.row_headings.iter().any(|label| label.len() > 12 || label.chars().any(char::is_control)) {
            return Err("invalid grid geometry");
        }
        if self.date_jump.is_some_and(|date| !(1..=9999).contains(&date.year) || !(1..=12).contains(&date.month)) {
            return Err("invalid grid date jump");
        }
        let mut targets = HashSet::new();
        let mut selected = false;
        let mut selectable = false;
        for cell in &self.cells {
            if cell.label.len() > 24 || cell.label.chars().any(char::is_control) || cell.markers.len() > 3 {
                return Err("invalid grid cell");
            }
            if let Some(preview) = &cell.preview
                && (!self.split_preview || cell.result_id.is_none()
                    || preview.rows.len() > MAX_GRID_PREVIEW_ROWS || preview.total > 4096 || !text(&preview.summary, 80)
                    || preview.rows.len() != (preview.total as usize).min(MAX_GRID_PREVIEW_ROWS)
                    || preview.rows.iter().any(|row| !text(&row.title, 120) || !text(&row.subtitle, 48))) {
                return Err("invalid grid preview");
            }
            if let Some(id) = &cell.result_id {
                if !text(&cell.label, 24) || !targets.insert(id.as_str())
                    || !items.iter().any(|item| item.id == *id && item.actions.len() == 1) {
                    return Err("invalid grid cell target");
                }
                selectable = true;
                selected |= preferred == Some(id.as_str());
            } else if cell.highlighted || !cell.markers.is_empty() {
                return Err("decorative grid cell cannot carry state");
            }
        }
        if !selectable || (preferred.is_some() && !selected) {
            return Err("invalid grid selection");
        }
        let mut roles = HashSet::new();
        for control in &self.controls {
            if !roles.insert(control.kind) || !targets.insert(control.result_id.as_str())
                || !items.iter().any(|item| item.id == control.result_id && item.actions.len() == 1 && text(&item.title, 64)) {
                return Err("invalid grid control");
            }
        }
        if let Some(recovery) = &self.recovery {
            if !self.split_preview || !text(&recovery.title, 80) || !text(&recovery.message, 300)
                || self.cells.iter().any(|cell| cell.preview.is_some() || !cell.markers.is_empty()) {
                return Err("invalid grid recovery panel");
            }
            if let Some(id) = &recovery.result_id
                && (!targets.insert(id.as_str())
                    || !items.iter().any(|item| item.id == *id && item.actions.len() == 1)) {
                return Err("invalid grid recovery target");
            }
        }
        if targets.len() != items.len() { return Err("grid must cover every result"); }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusKind {
    Info,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Summary {
    pub title: String,
    pub subtitle: Option<String>,
    pub secondary: Option<SummaryItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SummaryItem {
    pub label: String,
    pub value: String,
    /// Independent secondary line, e.g. a start time. Never an action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Groups partition the flat result list in its original order. Headers are
/// never selectable and never introduce additional action targets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub result_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Normal,
    Muted,
    Accent,
}

/// Semantic, host-owned glyphs, not arbitrary image paths or URLs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Icon {
    Circle,
    CheckCircle,
    Clock,
    Calendar,
    People,
    Repeat,
    Video,
    Link,
    Copy,
    Info,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Accessory {
    pub icon: Option<Icon>,
    pub text: Option<String>,
    #[serde(default)]
    pub tone: Tone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowPresentation {
    pub result_id: String,
    pub leading_icon: Option<Icon>,
    /// Optional sRGB identity colour, restricted to the leading marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker_rgb: Option<[u8; 3]>,
    pub leading_text: Option<String>,
    #[serde(default)]
    pub tone: Tone,
    #[serde(default)]
    pub accessories: Vec<Accessory>,
}

/// A single-selection control for a foreground session. User selections are
/// sent through Query.filters, not invocation context or settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    pub id: String,
    pub label: String,
    pub selected: String,
    pub options: Vec<FilterOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilterOption {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultDetails {
    pub result_id: String,
    pub fields: Vec<DetailField>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub action_icons: Vec<ActionIcon>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DetailField {
    pub label: String,
    pub value: String,
    pub icon: Option<Icon>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionIcon {
    pub action_id: String,
    pub icon: Icon,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsInfo {
    pub status: String,
    pub choices: Vec<SettingChoices>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingChoices {
    pub setting_id: String,
    pub options: Vec<SettingOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingOption {
    pub value: String,
    pub label: String,
}

fn text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

fn optional_text(value: Option<&str>, max: usize) -> bool {
    value.is_none_or(|value| text(value, max))
}

impl ListPresentation {
    /// Call after validating the corresponding flat results and query limit.
    /// Presentation metadata cannot create, reorder or duplicate action targets.
    pub fn validate(&self, items: &[SearchResult]) -> Result<(), &'static str> {
        if !optional_text(self.search_placeholder.as_deref(), 128) {
            return Err("invalid presentation search placeholder");
        }
        if let Some(summary) = &self.summary
            && (!text(&summary.title, 256) || !optional_text(summary.subtitle.as_deref(), 512)
                || summary.secondary.as_ref().is_some_and(|item| !text(&item.label, 128) || !text(&item.value, 512) || !optional_text(item.detail.as_deref(), 128)))
        {
            return Err("invalid presentation summary");
        }
        if let Some(navigation) = &self.navigation
            && (self.grid.is_some() || self.settings_info.is_some()
                || !text(&navigation.prefix, 128) || navigation.back_query.len() > 8192
                || navigation.back_query.chars().any(char::is_control)
                || navigation.matches_query(&navigation.back_query)) {
            return Err("invalid nested query navigation");
        }
        if let Some(grid) = &self.grid {
            if self.summary.as_ref().is_none_or(|summary| summary.secondary.is_some())
                || self.status.is_some() || self.settings_info.is_some() || self.search_placeholder.is_some()
                || !self.groups.is_empty() || !self.rows.is_empty() || !self.filters.is_empty()
                || !self.details.is_empty() || !self.details_on_activate.is_empty() {
                return Err("grid cannot be combined with list or status metadata");
            }
            grid.validate(items, self.preferred_result.as_deref())?;
        }
        if self.status.is_some()
            && (self.summary.as_ref().is_none_or(|summary| summary.subtitle.is_none() || summary.secondary.is_some())
                || !self.groups.is_empty() || !self.rows.is_empty() || !self.filters.is_empty()
                || items.len() > 1 || items.iter().any(|item| item.actions.len() != 1))
        {
            return Err("invalid status presentation");
        }
        if self.groups.len() > MAX_GROUPS || self.rows.len() > items.len() || self.filters.len() > MAX_FILTERS {
            return Err("presentation limit exceeded");
        }
        let mut group_ids = HashSet::new();
        let mut ordered = items.iter();
        for group in &self.groups {
            if !valid_id(&group.id) || !group_ids.insert(&group.id) || !text(&group.title, 128)
                || !optional_text(group.subtitle.as_deref(), 128) || group.result_ids.is_empty()
                || group.result_ids.len() > items.len() {
                return Err("invalid presentation group");
            }
            for id in &group.result_ids {
                if ordered.next().is_none_or(|item| &item.id != id) {
                    return Err("presentation groups must follow result order");
                }
            }
        }
        if !self.groups.is_empty() && ordered.next().is_some() {
            return Err("presentation groups must cover every result");
        }
        let ids: HashSet<_> = items.iter().map(|item| item.id.as_str()).collect();
        if self.preferred_result.as_deref().is_some_and(|id| !ids.contains(id))
            || (self.status.is_some() && (self.preferred_result.is_some() || !self.details_on_activate.is_empty()))
        {
            return Err("invalid preferred result");
        }
        let mut detail_ids = HashSet::new();
        if self.details_on_activate.len() > items.len() || self.details_on_activate.iter().any(|id|
            !detail_ids.insert(id) || !items.iter().any(|item| &item.id == id && item.preview.as_ref().is_some_and(|value| !value.trim().is_empty())))
        {
            return Err("invalid default detail target");
        }
        let mut structured_ids = HashSet::new();
        if self.details.len() > items.len() || self.details.iter().any(|detail|
            !ids.contains(detail.result_id.as_str()) || !structured_ids.insert(&detail.result_id)
                || detail.fields.is_empty() || detail.fields.len() > 8
                || detail.fields.iter().any(|field| !text(&field.label, 64) || !text(&field.value, 256))) {
            return Err("invalid structured result details");
        }
        for detail in &self.details {
            let item = items.iter().find(|item| item.id == detail.result_id).ok_or("unknown detail result")?;
            let mut action_ids = HashSet::new();
            if detail.action_icons.len() > item.actions.len() || detail.action_icons.iter().any(|entry|
                !action_ids.insert(&entry.action_id) || !item.actions.iter().any(|action| action.id == entry.action_id)) {
                return Err("invalid detail action icon");
            }
        }
        if let Some(info) = &self.settings_info {
            if !items.is_empty() || self.status.is_some() || self.summary.is_some() || !self.groups.is_empty()
                || !self.rows.is_empty() || !self.filters.is_empty() || self.search_placeholder.is_some()
                || !text(&info.status, 512) || info.choices.len() > 32 {
                return Err("invalid settings information");
            }
            let mut fields = HashSet::new();
            for choice in &info.choices {
                let mut values = HashSet::new();
                if !valid_id(&choice.setting_id) || !fields.insert(&choice.setting_id)
                    || choice.options.is_empty() || choice.options.len() > MAX_FILTER_OPTIONS
                    || choice.options.iter().any(|option| !values.insert(&option.value)
                        || option.value.len() > 1024 || option.value.chars().any(char::is_control)
                        || !text(&option.label, 128)) {
                    return Err("invalid dynamic setting choices");
                }
            }
        }
        let mut row_ids = HashSet::new();
        for row in &self.rows {
            if !ids.contains(row.result_id.as_str()) || !row_ids.insert(&row.result_id)
                || !optional_text(row.leading_text.as_deref(), 128) || row.accessories.len() > MAX_ACCESSORIES
                || (row.marker_rgb.is_some() && row.leading_icon.is_none()) {
                return Err("invalid presentation row");
            }
            for accessory in &row.accessories {
                if (accessory.icon.is_none() && accessory.text.is_none()) || !optional_text(accessory.text.as_deref(), 128) {
                    return Err("invalid presentation accessory");
                }
            }
        }
        let mut filter_ids = HashSet::new();
        for filter in &self.filters {
            if !valid_id(&filter.id) || !filter_ids.insert(&filter.id) || !text(&filter.label, 128)
                || filter.options.is_empty() || filter.options.len() > MAX_FILTER_OPTIONS {
                return Err("invalid presentation filter");
            }
            let mut options = HashSet::new();
            for option in &filter.options {
                if !valid_id(&option.id) || !options.insert(&option.id) || !text(&option.label, 128) {
                    return Err("invalid presentation filter option");
                }
            }
            if !options.contains(&filter.selected) {
                return Err("unknown selected filter option");
            }
        }
        Ok(())
    }
}
