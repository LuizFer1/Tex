use tex_platform::{Rect, WorkArea};

pub const POPUP_WIDTH: f32 = 700.0;
pub const HISTORY_WIDTH: f32 = 900.0;
pub const HUD_GAP: f32 = 64.0;
pub const BAR_GAP: f32 = 12.0;
pub const PREVIEW_GAP: f32 = 16.0;
pub const ONBOARDING_WIDTH: f32 = 640.0;
pub const ONBOARDING_HEIGHT: f32 = 480.0;

/// Rounds a logical length to physical pixels at the given scale.
pub fn physical(logical: f32, scale: f32) -> i32 {
    (logical * scale).round() as i32
}

/// Top-left corner in physical pixels: centered horizontally, top edge at 15% of the work area height.
pub fn popup_origin(area: &WorkArea, logical_width: f32) -> (i32, i32) {
    let width = (logical_width * area.scale).round() as u32;
    let x = area.x + (area.width.saturating_sub(width) / 2) as i32;
    let y = area.y + (area.height * 15 / 100) as i32;
    (x, y)
}

/// Top-left corner in physical pixels that centers a window in the work area.
pub fn centered_origin(area: &WorkArea, logical_width: f32, logical_height: f32) -> (i32, i32) {
    let width = physical(logical_width, area.scale).max(0) as u32;
    let height = physical(logical_height, area.scale).max(0) as u32;
    let x = area.x + (area.width.saturating_sub(width) / 2) as i32;
    let y = area.y + (area.height.saturating_sub(height) / 2) as i32;
    (x, y)
}

/// Top-left corner in physical pixels of the copy notice: centered horizontally, `HUD_GAP`
/// above the bottom edge of the work area.
pub fn hud_origin(area: &WorkArea, width: i32, height: i32) -> (i32, i32) {
    let x = area.x + (area.width as i32 - width) / 2;
    let y = area.y + area.height as i32 - height - physical(HUD_GAP, area.scale);
    (x, y)
}

/// Top-left corner in physical pixels of the capture bar: centered on the monitor, `BAR_GAP`
/// below its top edge.
pub fn bar_origin(monitor: &Rect, scale: f32, width: i32) -> (i32, i32) {
    let x = monitor.x + (monitor.w - width) / 2;
    let y = monitor.y + physical(BAR_GAP, scale);
    (x, y)
}

/// Top-left corner in physical pixels of the preview: `PREVIEW_GAP` from the bottom right corner
/// of the work area.
pub fn preview_origin(area: &WorkArea, width: i32, height: i32) -> (i32, i32) {
    let gap = physical(PREVIEW_GAP, area.scale);
    let x = area.x + area.width as i32 - width - gap;
    let y = area.y + area.height as i32 - height - gap;
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: i32, y: i32, width: u32, height: u32, scale: f32) -> WorkArea {
        WorkArea {
            x,
            y,
            width,
            height,
            scale,
        }
    }

    #[test]
    fn centers_on_primary_monitor() {
        assert_eq!(
            popup_origin(&area(0, 0, 1920, 1040, 1.0), 640.0),
            (640, 156)
        );
    }

    #[test]
    fn scales_width_by_monitor_dpi() {
        assert_eq!(
            popup_origin(&area(0, 0, 2560, 1400, 1.5), 640.0),
            (800, 210)
        );
    }

    #[test]
    fn offsets_by_monitor_position() {
        assert_eq!(
            popup_origin(&area(-1920, 40, 1920, 1040, 1.0), 640.0),
            (-1280, 196)
        );
    }

    #[test]
    fn pins_to_left_edge_when_popup_is_wider_than_monitor() {
        assert_eq!(
            popup_origin(&area(100, 0, 500, 800, 1.0), 640.0),
            (100, 120)
        );
    }

    #[test]
    fn centers_a_window_in_the_work_area() {
        assert_eq!(
            centered_origin(&area(0, 0, 1920, 1040, 1.0), 640.0, 480.0),
            (640, 280)
        );
        assert_eq!(
            centered_origin(&area(-1920, 0, 3840, 2080, 2.0), 640.0, 480.0),
            (-640, 560)
        );
    }

    #[test]
    fn the_notice_sits_at_the_bottom_center_above_the_edge() {
        assert_eq!(
            hud_origin(&area(0, 0, 1920, 1040, 1.0), 200, 36),
            (860, 940)
        );
        assert_eq!(
            hud_origin(&area(-1920, 100, 1920, 1000, 1.5), 300, 54),
            (-1110, 950)
        );
    }

    #[test]
    fn the_bar_is_centered_below_the_monitor_top() {
        let monitor = Rect {
            x: -1920,
            y: 0,
            w: 1920,
            h: 1080,
        };
        assert_eq!(bar_origin(&monitor, 1.0, 340), (-1130, 12));
        assert_eq!(bar_origin(&monitor, 1.5, 340), (-1130, 18));
    }

    #[test]
    fn the_preview_sits_in_the_bottom_right_corner() {
        assert_eq!(
            preview_origin(&area(0, 0, 1920, 1040, 1.0), 280, 202),
            (1624, 822)
        );
        assert_eq!(
            preview_origin(&area(1920, 0, 2560, 1400, 1.5), 420, 303),
            (4036, 1073)
        );
    }

    #[test]
    fn physical_rounds_logical_lengths() {
        assert_eq!(physical(6.0, 1.0), 6);
        assert_eq!(physical(6.0, 1.25), 8);
        assert_eq!(physical(26.0, 1.5), 39);
    }
}
