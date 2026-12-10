//! Launcher geometry in logical pixels; independent of the desktop scale factor.
//! Keep the application list steady while typing and never resize for pending
//! plugin replies. The compositor owns placement and window shadows.
pub const WIDTH: f32 = 620.0;
pub const FULL_HEIGHT: u16 = 420;
pub const APP_ROW_HEIGHT: u16 = 40;
pub const PLUGIN_ROW_HEIGHT: u16 = 46;
pub const ACTION_ROW_HEIGHT: u16 = 40;
pub const RADIUS: f32 = 14.0;

pub fn applications(count: usize, scanning: bool) -> u16 {
    if count == 0 && !scanning { 232 } else { FULL_HEIGHT }
}

pub fn plugin(count: usize) -> u16 {
    // Leave room for the field, heading, keycaps and wrapped notices.
    let rows = count.clamp(1, 6) as u16;
    (158 + PLUGIN_ROW_HEIGHT * rows + 3 * (rows - 1)).max(232)
}

pub fn actions(count: usize, preview: bool) -> u16 {
    let rows = count.clamp(1, 6) as u16;
    let header = if preview { 150 } else { 122 };
    (header + ACTION_ROW_HEIGHT * rows + 3 * (rows - 1)).max(210)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_modes_are_bounded_and_applications_stay_steady() {
        assert_eq!(applications(1, false), FULL_HEIGHT);
        assert_eq!(applications(116, false), FULL_HEIGHT);
        assert_eq!(applications(0, true), FULL_HEIGHT);
        assert!(applications(0, false) < FULL_HEIGHT);
        assert!(plugin(1) < FULL_HEIGHT);
        assert_eq!(plugin(0), plugin(1));
        assert_eq!(plugin(usize::MAX), plugin(6));
        assert_eq!(actions(usize::MAX, true), actions(6, true));
        assert!(actions(2, true) < FULL_HEIGHT);
    }
}
