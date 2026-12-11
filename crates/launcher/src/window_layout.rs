//! Launcher geometry in logical pixels; independent of the desktop scale factor.
//! Keep the application list steady while typing and never resize for pending
//! plugin replies. The compositor owns placement and window shadows.
pub const WIDTH: f32 = 620.0;
pub const FULL_HEIGHT: u16 = 420;
pub const RICH_WIDTH: f32 = 760.0;
pub const RICH_HEIGHT: u16 = 560;
// Full-height grid lanes leave room for the header, context and footer.
pub const GRID_CELL_HEIGHT: u16 = 54;
pub const RICH_ROW_HEIGHT: u16 = 36;
pub const RICH_GROUP_HEIGHT: u16 = 20;
pub const STATUS_HEIGHT: u16 = 280;
pub const APP_ROW_HEIGHT: u16 = 40;
pub const PLUGIN_ROW_HEIGHT: u16 = 46;
pub const ACTION_ROW_HEIGHT: u16 = 40;
pub const MENU_ROW_HEIGHT: u16 = 34;
pub const RADIUS: f32 = 14.0;
// macOS clips the native surface itself. Keep the drawn panel flush with
// that mask; on other platforms retain the previous transparent inset.
#[cfg(target_os = "macos")]
pub const PANEL_INSET: u16 = 0;
#[cfg(not(target_os = "macos"))]
pub const PANEL_INSET: u16 = 2;
pub const CONTENT_PADDING: u16 = 14 - PANEL_INSET;
pub const ROW_GAP: u16 = 3;
pub const VISIBLE_ROWS: usize = oml_core::VISIBLE_RESULTS;

/// Match the actual calendar lanes, including the optional heading row.
/// Both the preview and separator use this height instead of a magic number.
pub fn grid_body_height(rows: usize, headings: bool) -> u16 {
    let rows = rows.clamp(1, 6) as u16;
    rows * GRID_CELL_HEIGHT + (rows - 1) * ROW_GAP + if headings { 20 + ROW_GAP } else { 0 }
}

pub fn action_range(count: usize, selected: usize) -> std::ops::Range<usize> {
    viewport_range(count, selected, VISIBLE_ROWS)
}

/// The selected flat result remains visible, including when a group spans
/// pages. Headers are not part of selection or scroll arithmetic.
pub fn viewport_range(count: usize, selected: usize, capacity: usize) -> std::ops::Range<usize> {
    let visible = count.min(capacity);
    let start = selected.saturating_sub(capacity / 2).min(count - visible);
    start..start + visible
}

/// Group headers and result rows share fixed logical-pixel geometry with the
/// rich list renderer. Headers are not selectable and appear exactly once.
pub fn rich_group_headers(list: &oml_plugin_sdk::presentation::ListPresentation) -> impl Iterator<Item = (usize, &oml_plugin_sdk::presentation::Group)> {
    list.groups.iter().scan(0, |offset, group| {
        let start = *offset;
        *offset += group.result_ids.len();
        Some((start, group))
    })
}

pub fn rich_row_bounds(list: &oml_plugin_sdk::presentation::ListPresentation, index: usize) -> (f32, f32) {
    let headers = rich_group_headers(list).take_while(|(start, _)| *start <= index).count();
    let top = index as f32 * f32::from(RICH_ROW_HEIGHT + ROW_GAP)
        + headers as f32 * f32::from(RICH_GROUP_HEIGHT + ROW_GAP);
    (top, top + f32::from(RICH_ROW_HEIGHT))
}

/// Scroll the minimum necessary distance to reveal the whole selected row.
/// Unlike a centered result slice, this leaves visible selections untouched.
pub fn reveal_offset(offset: f32, height: f32, (top, bottom): (f32, f32)) -> f32 {
    if height <= 0.0 { return offset; }
    if top < offset || bottom - top > height { top }
    else if bottom > offset + height { bottom - height }
    else { offset }
}

/// When navigating upwards into a new group, reveal its heading as well if
/// it fits. Downward navigation still scrolls only far enough for the row.
pub fn rich_reveal_offset(list: &oml_plugin_sdk::presentation::ListPresentation, index: usize, offset: f32, height: f32) -> f32 {
    let (mut top, bottom) = rich_row_bounds(list, index);
    if top < offset && rich_group_headers(list).any(|(start, _)| start == index) {
        let with_header = top - f32::from(RICH_GROUP_HEIGHT + ROW_GAP);
        if bottom - with_header <= height { top = with_header; }
    }
    reveal_offset(offset, height, (top, bottom))
}

#[derive(Debug, Default)]
pub struct RichViewport {
    pub offset: f32,
    pub height: Option<f32>,
    // Native Scrollable does not report a viewport if all content fits. In
    // that case no initial reveal is needed; wait for its first real report.
    pub reveal_on_measure: bool,
    pub restore_pending: bool,
}

/// Geometry for a passive viewport indicator, not a second scrolling control.
pub fn scroll_thumb(
    total: usize,
    range: std::ops::Range<usize>,
    row_height: u16,
) -> Option<(f32, f32, f32)> {
    let visible = range.end.checked_sub(range.start)?;
    if visible == 0 || visible >= total || range.end > total {
        return None;
    }
    let track = visible as f32 * f32::from(row_height)
        + (visible - 1) as f32 * f32::from(ROW_GAP);
    let thumb = (track * visible as f32 / total as f32).clamp(12.0_f32.min(track), track);
    let top = (track - thumb) * range.start as f32 / (total - visible) as f32;
    Some((track, top, thumb))
}

/// A nested status belongs to the same dedicated workspace as its parent.
/// Standalone status commands retain their existing compact geometry.
pub fn rich_height(status: bool, nested: bool) -> u16 {
    if status && !nested { STATUS_HEIGHT } else { RICH_HEIGHT }
}

pub fn applications(count: usize, scanning: bool) -> u16 {
    if count == 0 && !scanning { 232 } else { FULL_HEIGHT }
}

pub fn plugin(count: usize) -> u16 {
    // Status messages may wrap; give them more room than a single result.
    if count == 0 {
        return 232;
    }
    let rows = count.min(VISIBLE_ROWS) as u16;
    (158 + PLUGIN_ROW_HEIGHT * rows + ROW_GAP * (rows - 1)).max(216)
}

pub fn menu_rows_height(count: usize) -> u16 {
    let rows = count.min(VISIBLE_ROWS) as u16;
    MENU_ROW_HEIGHT * rows + ROW_GAP * rows.saturating_sub(1)
}

pub fn actions(count: usize, preview: bool) -> u16 {
    let rows = count.clamp(1, VISIBLE_ROWS) as u16;
    let header = if preview { 150 } else { 122 };
    (header + ACTION_ROW_HEIGHT * rows + ROW_GAP * (rows - 1)).max(210)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_preview_matches_lane_geometry() {
        assert_eq!(grid_body_height(6, true), 362);
        assert_eq!(grid_body_height(6, false), 339);
        assert_eq!(grid_body_height(1, true), 77);
        assert_eq!(grid_body_height(1, false), 54);
    }

    #[test]
    fn action_viewport_stays_full_and_contains_selection() {
        assert_eq!(action_range(0, 0), 0..0);
        assert_eq!(action_range(2, 1), 0..2);
        for selected in 0..16 {
            let range = action_range(16, selected);
            assert_eq!(range.len(), VISIBLE_ROWS);
            assert!(range.contains(&selected));
        }
        assert_eq!(action_range(16, 15), 10..16);
    }

    #[test]
    fn rich_row_geometry_includes_each_group_header_once() {
        use oml_plugin_sdk::presentation::{Group, ListPresentation};
        let list = ListPresentation { groups: vec![
            Group { id: "today".into(), title: "Today".into(), subtitle: None, result_ids: vec!["a".into(), "b".into(), "c".into()] },
            Group { id: "tomorrow".into(), title: "Tomorrow".into(), subtitle: None, result_ids: vec!["d".into(), "e".into()] },
        ], ..Default::default() };
        assert_eq!(rich_group_headers(&list).map(|(index, group)| (index, group.id.as_str())).collect::<Vec<_>>(), vec![(0, "today"), (3, "tomorrow")]);
        assert_eq!(rich_row_bounds(&list, 0), (23.0, 59.0));
        assert_eq!(rich_row_bounds(&list, 4), (202.0, 238.0));
        assert_eq!(rich_row_bounds(&ListPresentation::default(), 0), (0.0, 36.0));
    }

    #[test]
    fn reveal_moves_only_when_selection_leaves_viewport() {
        assert_eq!(reveal_offset(0.0, 350.0, (202.0, 238.0)), 0.0);
        assert_eq!(reveal_offset(100.0, 350.0, (202.0, 238.0)), 100.0);
        assert_eq!(reveal_offset(100.0, 350.0, (470.0, 506.0)), 156.0);
        assert_eq!(reveal_offset(156.0, 350.0, (100.0, 136.0)), 100.0);
        assert_eq!(reveal_offset(0.0, 20.0, (202.0, 238.0)), 202.0);
    }

    #[test]
    fn rich_reveal_can_reach_all_64_rows_in_both_directions() {
        use oml_plugin_sdk::presentation::{Group, ListPresentation};
        let groups = (0..64).map(|index| Group { id: format!("group-{index}"), title: format!("Day {index}"), subtitle: None, result_ids: vec![format!("row-{index}")] }).collect();
        let list = ListPresentation { groups, ..Default::default() };
        let mut offset = 0.0;
        let height = 330.0;
        for index in (0..64).chain((0..64).rev()) {
            let (top, bottom) = rich_row_bounds(&list, index);
            offset = rich_reveal_offset(&list, index, offset, height);
            assert!(offset <= top && bottom <= offset + height);
        }
        assert_eq!(offset, 0.0); // First date heading is visible again.
    }

    #[test]
    fn scroll_indicator_tracks_viewport_and_stays_bounded() {
        assert!(scroll_thumb(0, 0..0, APP_ROW_HEIGHT).is_none());
        assert!(scroll_thumb(6, 0..6, APP_ROW_HEIGHT).is_none());
        assert!(scroll_thumb(7, 2..8, APP_ROW_HEIGHT).is_none());
        let (track, top, thumb) = scroll_thumb(116, 0..6, APP_ROW_HEIGHT).unwrap();
        assert_eq!(track, 255.0);
        assert_eq!(top, 0.0);
        assert!((12.0..track).contains(&thumb));
        let (_, middle, _) = scroll_thumb(116, 55..61, APP_ROW_HEIGHT).unwrap();
        assert!((middle - (track - thumb) / 2.0).abs() < 0.001);
        let (_, bottom, _) = scroll_thumb(116, 110..116, APP_ROW_HEIGHT).unwrap();
        assert!((bottom + thumb - track).abs() < 0.001);
    }

    #[test]
    fn overlay_height_is_bounded_by_visible_choices() {
        assert_eq!(menu_rows_height(0), 0);
        assert_eq!(menu_rows_height(1), MENU_ROW_HEIGHT);
        assert_eq!(menu_rows_height(64), menu_rows_height(VISIBLE_ROWS));
        assert!(menu_rows_height(VISIBLE_ROWS) < RICH_HEIGHT / 2);
    }

    #[test]
    fn dedicated_views_share_geometry_including_nested_status() {
        assert_eq!(rich_height(false, false), RICH_HEIGHT); // Grid / schedule
        assert_eq!(rich_height(false, true), RICH_HEIGHT); // Daily schedule
        assert_eq!(rich_height(true, true), RICH_HEIGHT); // Nested status
        assert_eq!(rich_height(true, false), STATUS_HEIGHT); // Standalone status
    }

    #[test]
    fn compact_modes_are_bounded_and_applications_stay_steady() {
        assert_eq!(applications(1, false), FULL_HEIGHT);
        assert_eq!(applications(116, false), FULL_HEIGHT);
        assert_eq!(applications(0, true), FULL_HEIGHT);
        assert!(applications(0, false) < FULL_HEIGHT);
        assert!(plugin(1) < FULL_HEIGHT);
        assert_eq!(plugin(0), 232);
        assert_eq!(plugin(1), 216);
        assert!(plugin(2) > plugin(1));
        assert_eq!(plugin(usize::MAX), plugin(6));
        assert_eq!(actions(usize::MAX, true), actions(6, true));
        assert!(actions(2, true) < FULL_HEIGHT);
    }
}
