//! Launcher geometry in logical pixels; independent of the desktop scale factor.
//! Keep the application list steady while typing and never resize for pending
//! plugin replies. The compositor owns placement and window shadows.
pub const WIDTH: f32 = 620.0;
pub const FULL_HEIGHT: u16 = 420;
pub const RICH_WIDTH: f32 = 760.0;
pub const RICH_HEIGHT: u16 = 560;
pub const RICH_ROW_HEIGHT: u16 = 36;
pub const RICH_VISIBLE_ROWS: usize = 8;
pub const STATUS_HEIGHT: u16 = 280;
pub const APP_ROW_HEIGHT: u16 = 40;
pub const PLUGIN_ROW_HEIGHT: u16 = 46;
pub const ACTION_ROW_HEIGHT: u16 = 40;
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

pub fn actions(count: usize, preview: bool) -> u16 {
    let rows = count.clamp(1, VISIBLE_ROWS) as u16;
    let header = if preview { 150 } else { 122 };
    (header + ACTION_ROW_HEIGHT * rows + ROW_GAP * (rows - 1)).max(210)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn rich_viewport_contains_every_selection_without_blank_tail() {
        assert_eq!(viewport_range(0, 0, RICH_VISIBLE_ROWS), 0..0);
        for selected in 0..64 {
            let range = viewport_range(64, selected, RICH_VISIBLE_ROWS);
            assert_eq!(range.len(), RICH_VISIBLE_ROWS);
            assert!(range.contains(&selected));
        }
        assert_eq!(viewport_range(64, 63, RICH_VISIBLE_ROWS), 56..64);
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
