//! The picture editor's rules, without window or Slint types: how the picture is fitted, zoomed and
//! scrolled, the crop frame, the palettes, the suggested file name, and the choices behind the
//! questions the window asks. View points are physical pixels of the canvas; picture points are
//! pixels of the original picture.

use tex_platform::LocalTime;
use tex_snip::{Pen, Rect, View};

/// Space kept around a fitted picture, in physical pixels.
pub const MARGIN: f32 = 24.0;
pub const MAX_ZOOM: f32 = 4.0;
/// The lowest zoom Ctrl+wheel reaches: 10%, or the fitted zoom when that is smaller.
pub const MIN_ZOOM: f32 = 0.1;
/// Eraser radius, in physical pixels of the view.
pub const ERASER_RADIUS: f32 = 8.0;
/// How close, in physical pixels, a press must be to a crop handle to grab it.
pub const HANDLE_REACH: f32 = 10.0;
/// The smallest side of a crop, in pixels of the picture.
pub const MIN_CROP: i32 = 8;
pub const DEFAULT_SIZE: (f32, f32) = (1000.0, 700.0);
pub const MIN_SIZE: (f32, f32) = (720.0, 480.0);

pub const PEN_COLORS: [u32; 6] = [0xE5352B, 0xF5A623, 0x2E9E3F, 0x2F6BFF, 0x1A1A1A, 0xFFFFFF];
pub const HIGHLIGHTER_COLORS: [u32; 6] =
    [0xFFE34D, 0x9BE86B, 0x6FD8FF, 0xFF9BD2, 0xFFB866, 0xC9A6FF];
pub const PEN_WIDTHS: [f32; 3] = [3.0, 6.0, 12.0];
pub const HIGHLIGHTER_WIDTHS: [f32; 3] = [14.0, 24.0, 36.0];

/// A rectangle in physical view pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The zoom at which the whole crop fits in the view with its margins, never above 100%.
pub fn fit_scale(crop: &Rect, width: u32, height: u32) -> f32 {
    let room_w = (width as f32 - 2.0 * MARGIN).max(1.0);
    let room_h = (height as f32 - 2.0 * MARGIN).max(1.0);
    (room_w / crop.w.max(1) as f32)
        .min(room_h / crop.h.max(1) as f32)
        .min(1.0)
}

/// The view of the whole crop, fitted.
pub fn fit(crop: &Rect, width: u32, height: u32) -> View {
    centered(crop, fit_scale(crop, width, height), width, height)
}

/// 100%, with the middle of the crop in the middle of the view.
pub fn actual(crop: &Rect, width: u32, height: u32) -> View {
    centered(crop, 1.0, width, height)
}

fn centered(crop: &Rect, scale: f32, width: u32, height: u32) -> View {
    View {
        scale,
        x: centered_offset(crop.w, scale, width),
        y: centered_offset(crop.h, scale, height),
        width,
        height,
    }
}

fn centered_offset(size: i32, scale: f32, room: u32) -> f32 {
    size as f32 * scale / 2.0 - room as f32 / 2.0
}

/// Keeps the picture in the view: centred when it is smaller, otherwise no farther than its edges.
pub fn clamp(view: View, crop: &Rect) -> View {
    View {
        x: clamp_offset(view.x, crop.w, view.scale, view.width),
        y: clamp_offset(view.y, crop.h, view.scale, view.height),
        ..view
    }
}

fn clamp_offset(offset: f32, size: i32, scale: f32, room: u32) -> f32 {
    let content = size as f32 * scale;
    let room = room as f32;
    if content <= room {
        content / 2.0 - room / 2.0
    } else {
        offset.clamp(0.0, content - room)
    }
}

/// Multiplies the zoom by `factor` and keeps the picture point under `anchor` (physical view
/// pixels) where it was. `fit` is the fitted zoom, which sets the lowest zoom with `MIN_ZOOM`.
pub fn zoom(view: View, crop: &Rect, fit: f32, factor: f32, anchor: (f32, f32)) -> View {
    let scale = (view.scale * factor).clamp(fit.min(MIN_ZOOM), MAX_ZOOM);
    let point_x = (anchor.0 + view.x) / view.scale;
    let point_y = (anchor.1 + view.y) / view.scale;
    clamp(
        View {
            scale,
            x: point_x * scale - anchor.0,
            y: point_y * scale - anchor.1,
            ..view
        },
        crop,
    )
}

/// Scrolls by a delta in physical pixels; a positive `dy` moves the content down.
pub fn pan(view: View, crop: &Rect, dx: f32, dy: f32) -> View {
    clamp(
        View {
            x: view.x - dx,
            y: view.y - dy,
            ..view
        },
        crop,
    )
}

/// The view after the canvas changed size. A fitted picture stays fitted; otherwise the zoom
/// stays and the picture is kept in view.
pub fn resized(view: View, crop: &Rect, fitted: bool, width: u32, height: u32) -> View {
    if fitted {
        fit(crop, width, height)
    } else {
        clamp(
            View {
                width,
                height,
                ..view
            },
            crop,
        )
    }
}

/// The picture point under a physical view pixel.
pub fn to_image(view: &View, crop: &Rect, point: (f32, f32)) -> (f32, f32) {
    (
        (point.0 + view.x) / view.scale + crop.x as f32,
        (point.1 + view.y) / view.scale + crop.y as f32,
    )
}

/// The physical view pixel of a picture point.
pub fn to_view(view: &View, crop: &Rect, point: (f32, f32)) -> (f32, f32) {
    (
        (point.0 - crop.x as f32) * view.scale - view.x,
        (point.1 - crop.y as f32) * view.scale - view.y,
    )
}

/// Where a picture rectangle lies in the view, given the crop the view shows.
pub fn area_of(view: &View, crop: &Rect, rect: &Rect) -> Area {
    let (x, y) = to_view(view, crop, (rect.x as f32, rect.y as f32));
    Area {
        x,
        y,
        w: rect.w as f32 * view.scale,
        h: rect.h as f32 * view.scale,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    NorthWest,
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
}

pub const HANDLES: [Handle; 8] = [
    Handle::NorthWest,
    Handle::North,
    Handle::NorthEast,
    Handle::East,
    Handle::SouthEast,
    Handle::South,
    Handle::SouthWest,
    Handle::West,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grab {
    Handle(Handle),
    Inside,
    Outside,
}

/// Where a handle sits on a frame: its corner or the middle of its side.
pub fn handle_point(handle: Handle, area: Area) -> (f32, f32) {
    let (left, top) = (area.x, area.y);
    let (right, bottom) = (area.x + area.w, area.y + area.h);
    let (middle_x, middle_y) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    match handle {
        Handle::NorthWest => (left, top),
        Handle::North => (middle_x, top),
        Handle::NorthEast => (right, top),
        Handle::East => (right, middle_y),
        Handle::SouthEast => (right, bottom),
        Handle::South => (middle_x, bottom),
        Handle::SouthWest => (left, bottom),
        Handle::West => (left, middle_y),
    }
}

/// What a press at `point` (physical view pixels) on a frame takes: a handle within reach first,
/// then the frame's inside, then nothing.
pub fn grab(area: Area, point: (f32, f32)) -> Grab {
    for handle in HANDLES {
        let (x, y) = handle_point(handle, area);
        if (point.0 - x).abs() <= HANDLE_REACH && (point.1 - y).abs() <= HANDLE_REACH {
            return Grab::Handle(handle);
        }
    }
    let inside = point.0 >= area.x
        && point.0 <= area.x + area.w
        && point.1 >= area.y
        && point.1 <= area.y + area.h;
    if inside { Grab::Inside } else { Grab::Outside }
}

/// The frame after dragging `handle` to `point` (picture pixels). Only the sides the handle
/// touches move; the frame stays inside `bounds` and at least the minimum size.
pub fn resize(frame: Rect, handle: Handle, point: (f32, f32), bounds: &Rect) -> Rect {
    let (px, py) = (point.0.round() as i32, point.1.round() as i32);
    let west = matches!(handle, Handle::NorthWest | Handle::West | Handle::SouthWest);
    let east = matches!(handle, Handle::NorthEast | Handle::East | Handle::SouthEast);
    let north = matches!(
        handle,
        Handle::NorthWest | Handle::North | Handle::NorthEast
    );
    let south = matches!(
        handle,
        Handle::SouthWest | Handle::South | Handle::SouthEast
    );
    let (min_w, min_h) = minimum(bounds);
    let (x0, x1) = if west {
        edge(
            frame.x + frame.w,
            px,
            (bounds.x, bounds.x + bounds.w),
            min_w,
            true,
        )
    } else if east {
        edge(frame.x, px, (bounds.x, bounds.x + bounds.w), min_w, false)
    } else {
        (frame.x, frame.x + frame.w)
    };
    let (y0, y1) = if north {
        edge(
            frame.y + frame.h,
            py,
            (bounds.y, bounds.y + bounds.h),
            min_h,
            true,
        )
    } else if south {
        edge(frame.y, py, (bounds.y, bounds.y + bounds.h), min_h, false)
    } else {
        (frame.y, frame.y + frame.h)
    };
    Rect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    }
}

/// Moves one end of a span to `to`, keeping it inside `limits` and at least `min` long. `fixed`
/// is the end that stays; `low` says whether the moving end is the lower one.
fn edge(fixed: i32, to: i32, limits: (i32, i32), min: i32, low: bool) -> (i32, i32) {
    if low {
        ((to.min(fixed - min)).max(limits.0), fixed)
    } else {
        (fixed, (to.max(fixed + min)).min(limits.1))
    }
}

/// The frame moved by the pointer's travel from `from` to `to` (picture pixels), kept in `bounds`.
pub fn shift(frame: Rect, from: (f32, f32), to: (f32, f32), bounds: &Rect) -> Rect {
    let dx = to.0.round() as i32 - from.0.round() as i32;
    let dy = to.1.round() as i32 - from.1.round() as i32;
    Rect {
        x: (frame.x + dx)
            .min(bounds.x + bounds.w - frame.w)
            .max(bounds.x),
        y: (frame.y + dy)
            .min(bounds.y + bounds.h - frame.h)
            .max(bounds.y),
        ..frame
    }
}

/// The frame dragged out from `anchor` to `point` (picture pixels). The direction of the drag
/// does not matter, it is kept in `bounds` and at least the minimum size.
pub fn draw(anchor: (f32, f32), point: (f32, f32), bounds: &Rect) -> Rect {
    let (min_w, min_h) = minimum(bounds);
    let (ax, ay) = clamp_point(anchor, bounds);
    let (bx, by) = clamp_point(point, bounds);
    let (x0, x1) = span(ax, bx, (bounds.x, bounds.x + bounds.w), min_w);
    let (y0, y1) = span(ay, by, (bounds.y, bounds.y + bounds.h), min_h);
    Rect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    }
}

fn clamp_point(point: (f32, f32), bounds: &Rect) -> (i32, i32) {
    let x = point.0.round() as i32;
    let y = point.1.round() as i32;
    (
        x.clamp(bounds.x, bounds.x + bounds.w),
        y.clamp(bounds.y, bounds.y + bounds.h),
    )
}

/// The span between two coordinates, at least `min` long and grown on the side of `b`.
fn span(a: i32, b: i32, limits: (i32, i32), min: i32) -> (i32, i32) {
    let (mut low, mut high) = (a.min(b), a.max(b));
    if high - low < min {
        if b >= a {
            high = low + min;
        } else {
            low = high - min;
        }
    }
    if high > limits.1 {
        low -= high - limits.1;
        high = limits.1;
    }
    if low < limits.0 {
        high += limits.0 - low;
        low = limits.0;
    }
    (low.max(limits.0), high.min(limits.1))
}

/// The smallest crop width and height inside `bounds`.
fn minimum(bounds: &Rect) -> (i32, i32) {
    (MIN_CROP.min(bounds.w), MIN_CROP.min(bounds.h))
}

/// Whether a crop frame may be applied: not empty and at least the minimum size.
pub fn usable(frame: &Rect, bounds: &Rect) -> bool {
    let (min_w, min_h) = minimum(bounds);
    frame.w > 0 && frame.h > 0 && frame.w >= min_w && frame.h >= min_h
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Highlighter,
    Eraser,
    Crop,
}

impl Tool {
    pub fn from_index(index: i32) -> Tool {
        match index {
            1 => Tool::Highlighter,
            2 => Tool::Eraser,
            3 => Tool::Crop,
            _ => Tool::Pen,
        }
    }

    pub fn index(self) -> i32 {
        match self {
            Tool::Pen => 0,
            Tool::Highlighter => 1,
            Tool::Eraser => 2,
            Tool::Crop => 3,
        }
    }

    /// The pen a tool draws with, for the tools that draw.
    pub fn pen(self) -> Option<Pen> {
        match self {
            Tool::Pen => Some(Pen::Pen),
            Tool::Highlighter => Some(Pen::Highlighter),
            Tool::Eraser | Tool::Crop => None,
        }
    }
}

/// The colour and the thickness a pen or a highlighter keeps for itself, as indexes of its palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    pub color: usize,
    pub width: usize,
}

impl Style {
    pub const PEN: Style = Style { color: 0, width: 1 };
    pub const HIGHLIGHTER: Style = Style { color: 0, width: 1 };
}

pub fn colors(tool: Tool) -> &'static [u32] {
    match tool {
        Tool::Highlighter => &HIGHLIGHTER_COLORS,
        _ => &PEN_COLORS,
    }
}

pub fn widths(tool: Tool) -> &'static [f32] {
    match tool {
        Tool::Highlighter => &HIGHLIGHTER_WIDTHS,
        _ => &PEN_WIDTHS,
    }
}

pub fn rgb(hex: u32) -> [u8; 3] {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
}

/// What a bare letter does: P, H, E and C pick a tool.
pub fn tool_for_key(key: &str) -> Option<Tool> {
    match key.to_ascii_lowercase().as_str() {
        "p" => Some(Tool::Pen),
        "h" => Some(Tool::Highlighter),
        "e" => Some(Tool::Eraser),
        "c" => Some(Tool::Crop),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    Tool(Tool),
    Undo,
    Redo,
    Copy,
    Save,
    Fit,
    Actual,
    Enter,
    Escape,
}

/// The shortcut a key press means, or `None` for keys the editor does not use. Enter and Escape
/// arrive as `"\n"` and `"\u{1b}"`.
pub fn shortcut(key: &str, ctrl: bool, shift: bool, alt: bool) -> Option<Shortcut> {
    if alt {
        return None;
    }
    if !ctrl {
        return match key {
            "\n" | "\r" => Some(Shortcut::Enter),
            "\u{1b}" => Some(Shortcut::Escape),
            _ => tool_for_key(key).map(Shortcut::Tool),
        };
    }
    match (key.to_ascii_lowercase().as_str(), shift) {
        ("z", false) => Some(Shortcut::Undo),
        ("z", true) | ("y", _) => Some(Shortcut::Redo),
        ("c", false) => Some(Shortcut::Copy),
        ("s", false) => Some(Shortcut::Save),
        ("0", false) => Some(Shortcut::Fit),
        ("1", false) => Some(Shortcut::Actual),
        _ => None,
    }
}

/// The name a saved picture is suggested under: the prefix, the date and the time of day.
pub fn file_name(prefix: &str, time: LocalTime, second: u8) -> String {
    format!(
        "{prefix} {:04}-{:02}-{:02} {:02}{:02}{:02}.png",
        time.year, time.month, time.day, time.hour, time.minute, second
    )
}

/// The second of a Unix time in milliseconds. Time zones are whole minutes, so this is also the
/// local second.
pub fn second_of(unix_ms: i64) -> u8 {
    unix_ms.div_euclid(1000).rem_euclid(60) as u8
}

/// The window size for a work area of `width` by `height` logical pixels: the default size, or
/// 90% of the area when that is smaller, never below the minimum.
pub fn window_size(width: f32, height: f32) -> (f32, f32) {
    (
        (width * 0.9).min(DEFAULT_SIZE.0).max(MIN_SIZE.0).round(),
        (height * 0.9).min(DEFAULT_SIZE.1).max(MIN_SIZE.1).round(),
    )
}

/// The question the window is asking, while the picture has changes nobody has copied or saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// The window is closing.
    Close,
    /// A new picture waits to replace the one on the screen.
    Replace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Copy,
    Discard,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Nothing changes; a question keeps waiting if there is one.
    Keep,
    /// The question is dismissed and a waiting picture is dropped; the one on the screen stays.
    Forget,
    Close,
    /// The waiting picture replaces the one on the screen.
    Load,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Copy the picture first; its outcome decides with `settled`.
    Copy,
    Now(Next),
}

/// What a choice does. Copy waits for the clipboard, so the outcome is `settled`'s.
pub fn answer(ask: Ask, choice: Choice) -> Answer {
    match (ask, choice) {
        (_, Choice::Copy) => Answer::Copy,
        (Ask::Close, Choice::Discard) => Answer::Now(Next::Close),
        (Ask::Replace, Choice::Discard) => Answer::Now(Next::Load),
        (_, Choice::Cancel) => Answer::Now(Next::Forget),
    }
}

/// What follows a copy or a save that worked: when the picture is clean now, the question that
/// waited for it goes on; otherwise it keeps waiting.
pub fn settled(ask: Option<Ask>, clean: bool) -> Next {
    match (ask, clean) {
        (Some(Ask::Close), true) => Next::Close,
        (Some(Ask::Replace), true) => Next::Load,
        _ => Next::Keep,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opening {
    /// The picture on the screen is clean: the new one takes its place.
    Replace,
    /// It has changes: they are asked about first.
    Ask,
}

pub fn opening(dirty: bool) -> Opening {
    if dirty {
        Opening::Ask
    } else {
        Opening::Replace
    }
}

/// Whether a copy or a save that began at revision `started` may mark the picture clean: nothing
/// has changed since.
pub fn unchanged(started: u64, now: u64) -> bool {
    started == now
}

/// Whether any pixel is not opaque, which decides between the screen copy and the PNG copy.
pub fn has_transparency(pixels: &[u8]) -> bool {
    pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] < 255)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    fn view(scale: f32, x: f32, y: f32, width: u32, height: u32) -> View {
        View {
            scale,
            x,
            y,
            width,
            height,
        }
    }

    fn close(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
    }

    #[test]
    fn a_fitted_picture_is_never_above_one_hundred_percent() {
        assert_eq!(fit_scale(&rect(0, 0, 100, 80), 1000, 700), 1.0);
    }

    #[test]
    fn a_fitted_picture_keeps_its_margins() {
        let crop = rect(0, 0, 2000, 1000);
        let fitted = fit(&crop, 1000, 700);
        let area = area_of(&fitted, &crop, &crop);
        assert!((fitted.scale - 952.0 / 2000.0).abs() < 1e-5);
        assert!((area.x - MARGIN).abs() < 1e-3);
        assert!((area.w - 952.0).abs() < 1e-3);
        assert!(area.y >= MARGIN - 1e-3 && area.y + area.h <= 700.0 - MARGIN + 1e-3);
    }

    #[test]
    fn a_small_picture_is_centred() {
        let crop = rect(0, 0, 100, 100);
        let area = area_of(&fit(&crop, 400, 300), &crop, &crop);
        assert_eq!(area.x, 150.0);
        assert_eq!(area.y, 100.0);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let crop = rect(0, 0, 1000, 800);
        let shown = actual(&crop, 800, 600);
        let anchor = (300.0, 200.0);
        let before = to_image(&shown, &crop, anchor);
        let zoomed = zoom(shown, &crop, 0.6, 2.0, anchor);
        assert_eq!(zoomed.scale, 2.0);
        assert!(close(to_image(&zoomed, &crop, anchor), before));
    }

    #[test]
    fn zoom_stops_at_its_limits() {
        let crop = rect(0, 0, 1000, 800);
        let shown = fit(&crop, 800, 600);
        assert_eq!(
            zoom(shown, &crop, shown.scale, 100.0, (0.0, 0.0)).scale,
            MAX_ZOOM
        );
        assert_eq!(
            zoom(shown, &crop, shown.scale, 0.0001, (0.0, 0.0)).scale,
            MIN_ZOOM
        );
    }

    #[test]
    fn the_lowest_zoom_is_the_fit_when_the_fit_is_smaller() {
        let crop = rect(0, 0, 20_000, 1000);
        let shown = fit(&crop, 800, 600);
        assert!(shown.scale < MIN_ZOOM);
        assert_eq!(
            zoom(shown, &crop, shown.scale, 0.0001, (0.0, 0.0)).scale,
            shown.scale
        );
    }

    #[test]
    fn scrolling_stops_at_the_edges_of_the_picture() {
        let crop = rect(0, 0, 1000, 800);
        let shown = zoom(actual(&crop, 800, 600), &crop, 0.6, 2.0, (0.0, 0.0));
        let far_left = pan(shown, &crop, 100_000.0, 0.0);
        let far_right = pan(shown, &crop, -100_000.0, 0.0);
        assert_eq!(far_left.x, 0.0);
        assert_eq!(far_right.x, 2000.0 - 800.0);
    }

    #[test]
    fn a_picture_smaller_than_the_view_does_not_scroll() {
        let crop = rect(0, 0, 100, 100);
        let shown = fit(&crop, 400, 300);
        assert_eq!(pan(shown, &crop, 500.0, 500.0), shown);
    }

    #[test]
    fn a_fitted_picture_stays_fitted_when_the_canvas_changes() {
        let crop = rect(0, 0, 1600, 900);
        let before = fit(&crop, 800, 600);
        assert_eq!(
            resized(before, &crop, true, 1000, 700),
            fit(&crop, 1000, 700)
        );
    }

    #[test]
    fn a_zoomed_picture_keeps_its_zoom_when_the_canvas_changes() {
        let crop = rect(0, 0, 1600, 900);
        let zoomed = zoom(fit(&crop, 800, 600), &crop, 0.3, 2.0, (100.0, 100.0));
        let after = resized(zoomed, &crop, false, 1000, 700);
        assert_eq!(after.scale, zoomed.scale);
        assert_eq!((after.width, after.height), (1000, 700));
    }

    #[test]
    fn points_map_both_ways() {
        let crop = rect(40, 30, 500, 400);
        let shown = view(1.5, 12.0, 7.0, 800, 600);
        let point = (210.0, 99.0);
        let picture = to_image(&shown, &crop, point);
        assert!(close(to_view(&shown, &crop, picture), point));
    }

    #[test]
    fn a_handle_is_grabbed_before_the_inside_of_the_frame() {
        let area = Area {
            x: 100.0,
            y: 100.0,
            w: 200.0,
            h: 200.0,
        };
        assert_eq!(grab(area, (100.0, 100.0)), Grab::Handle(Handle::NorthWest));
        assert_eq!(grab(area, (300.0, 300.0)), Grab::Handle(Handle::SouthEast));
        assert_eq!(grab(area, (200.0, 200.0)), Grab::Inside);
        assert_eq!(grab(area, (50.0, 50.0)), Grab::Outside);
    }

    #[test]
    fn a_side_handle_moves_only_its_side() {
        let bounds = rect(0, 0, 500, 500);
        let moved = resize(rect(10, 10, 100, 100), Handle::East, (150.0, 60.0), &bounds);
        assert_eq!(moved, rect(10, 10, 140, 100));
    }

    #[test]
    fn a_frame_never_gets_smaller_than_the_minimum() {
        let bounds = rect(0, 0, 500, 500);
        let moved = resize(rect(10, 10, 100, 100), Handle::West, (200.0, 50.0), &bounds);
        assert_eq!(moved.w, MIN_CROP);
        assert_eq!(moved.x + moved.w, 110);
    }

    #[test]
    fn a_frame_stays_inside_the_picture() {
        let bounds = rect(0, 0, 500, 500);
        let moved = resize(
            rect(10, 10, 100, 100),
            Handle::SouthEast,
            (9999.0, 9999.0),
            &bounds,
        );
        assert_eq!(moved, rect(10, 10, 490, 490));
    }

    #[test]
    fn moving_a_frame_keeps_it_inside_the_picture() {
        let bounds = rect(0, 0, 500, 500);
        let frame = rect(10, 10, 100, 100);
        assert_eq!(
            shift(frame, (50.0, 50.0), (-500.0, -500.0), &bounds),
            rect(0, 0, 100, 100)
        );
        assert_eq!(
            shift(frame, (50.0, 50.0), (1000.0, 50.0), &bounds),
            rect(400, 10, 100, 100)
        );
    }

    #[test]
    fn a_frame_drawn_either_way_is_the_same_frame() {
        let bounds = rect(0, 0, 500, 500);
        let forward = draw((40.0, 60.0), (100.0, 100.0), &bounds);
        let backward = draw((100.0, 100.0), (40.0, 60.0), &bounds);
        assert_eq!(forward, rect(40, 60, 60, 40));
        assert_eq!(forward, backward);
    }

    #[test]
    fn a_drawn_frame_is_at_least_the_minimum() {
        let bounds = rect(0, 0, 500, 500);
        assert_eq!(
            draw((100.0, 100.0), (102.0, 103.0), &bounds),
            rect(100, 100, MIN_CROP, MIN_CROP)
        );
    }

    #[test]
    fn a_drawn_frame_stays_inside_the_picture() {
        let bounds = rect(0, 0, 500, 500);
        assert_eq!(
            draw((490.0, 490.0), (700.0, 700.0), &bounds),
            rect(490, 490, 10, 10)
        );
    }

    #[test]
    fn a_tiny_picture_can_be_cropped_whole() {
        let bounds = rect(0, 0, 5, 5);
        assert_eq!(draw((0.0, 0.0), (9.0, 9.0), &bounds), bounds);
        assert!(usable(&bounds, &bounds));
    }

    #[test]
    fn a_crop_needs_the_minimum_on_both_sides() {
        let bounds = rect(0, 0, 500, 500);
        assert!(!usable(&rect(0, 0, 7, 20), &bounds));
        assert!(!usable(&rect(0, 0, 20, 7), &bounds));
        assert!(usable(&rect(0, 0, 8, 8), &bounds));
        assert!(!usable(&rect(0, 0, 0, 0), &bounds));
    }

    #[test]
    fn the_file_name_has_the_prefix_the_date_and_the_time() {
        let time = LocalTime {
            year: 2026,
            month: 12,
            day: 29,
            hour: 14,
            minute: 30,
        };
        assert_eq!(
            file_name("Captura", time, 0),
            "Captura 2026-12-29 143000.png"
        );
        assert_eq!(
            file_name("Screenshot", time, 9),
            "Screenshot 2026-12-29 143009.png"
        );
    }

    #[test]
    fn the_second_is_the_second_of_the_unix_time() {
        assert_eq!(second_of(1_767_000_007_123), 7);
        assert_eq!(second_of(59_999), 59);
    }

    #[test]
    fn the_palettes_have_six_colours_and_growing_widths() {
        assert_eq!(PEN_COLORS.len(), 6);
        assert_eq!(HIGHLIGHTER_COLORS.len(), 6);
        assert!(PEN_WIDTHS.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(HIGHLIGHTER_WIDTHS.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(rgb(0xFF8000), [255, 128, 0]);
    }

    #[test]
    fn the_window_fits_the_work_area_and_never_goes_below_the_minimum() {
        assert_eq!(window_size(1920.0, 1080.0), (1000.0, 700.0));
        assert_eq!(window_size(800.0, 600.0), (720.0, 540.0));
        assert_eq!(window_size(600.0, 400.0), (720.0, 480.0));
    }

    #[test]
    fn tools_come_back_from_their_index() {
        for tool in [Tool::Pen, Tool::Highlighter, Tool::Eraser, Tool::Crop] {
            assert_eq!(Tool::from_index(tool.index()), tool);
        }
        assert_eq!(Tool::Eraser.pen(), None);
        assert_eq!(Tool::Highlighter.pen(), Some(Pen::Highlighter));
    }

    #[test]
    fn a_bare_letter_picks_a_tool_and_ctrl_letters_are_shortcuts() {
        assert_eq!(
            shortcut("c", false, false, false),
            Some(Shortcut::Tool(Tool::Crop))
        );
        assert_eq!(
            shortcut("C", false, true, false),
            Some(Shortcut::Tool(Tool::Crop))
        );
        assert_eq!(shortcut("c", true, false, false), Some(Shortcut::Copy));
        assert_eq!(shortcut("z", true, false, false), Some(Shortcut::Undo));
        assert_eq!(shortcut("z", true, true, false), Some(Shortcut::Redo));
        assert_eq!(shortcut("y", true, false, false), Some(Shortcut::Redo));
        assert_eq!(shortcut("s", true, false, false), Some(Shortcut::Save));
        assert_eq!(shortcut("0", true, false, false), Some(Shortcut::Fit));
        assert_eq!(shortcut("1", true, false, false), Some(Shortcut::Actual));
        assert_eq!(shortcut("\n", false, false, false), Some(Shortcut::Enter));
        assert_eq!(shortcut("\r", false, false, false), Some(Shortcut::Enter));
        assert_eq!(
            shortcut("\u{1b}", false, false, false),
            Some(Shortcut::Escape)
        );
    }

    #[test]
    fn other_keys_are_not_shortcuts() {
        assert_eq!(shortcut("x", false, false, false), None);
        assert_eq!(shortcut("x", true, false, false), None);
        assert_eq!(shortcut("c", true, false, true), None);
        assert_eq!(shortcut("p", false, false, true), None);
    }

    #[test]
    fn a_question_answers_as_the_table_says() {
        assert_eq!(answer(Ask::Close, Choice::Copy), Answer::Copy);
        assert_eq!(answer(Ask::Replace, Choice::Copy), Answer::Copy);
        assert_eq!(
            answer(Ask::Close, Choice::Discard),
            Answer::Now(Next::Close)
        );
        assert_eq!(
            answer(Ask::Replace, Choice::Discard),
            Answer::Now(Next::Load)
        );
        assert_eq!(
            answer(Ask::Close, Choice::Cancel),
            Answer::Now(Next::Forget)
        );
        assert_eq!(
            answer(Ask::Replace, Choice::Cancel),
            Answer::Now(Next::Forget)
        );
    }

    #[test]
    fn a_copy_or_save_settles_the_question_only_when_clean() {
        assert_eq!(settled(Some(Ask::Close), true), Next::Close);
        assert_eq!(settled(Some(Ask::Replace), true), Next::Load);
        assert_eq!(settled(Some(Ask::Close), false), Next::Keep);
        assert_eq!(settled(Some(Ask::Replace), false), Next::Keep);
        assert_eq!(settled(None, true), Next::Keep);
    }

    #[test]
    fn a_picture_with_changes_is_asked_about_before_it_is_replaced() {
        assert_eq!(opening(false), Opening::Replace);
        assert_eq!(opening(true), Opening::Ask);
    }

    #[test]
    fn a_copy_marks_the_picture_clean_only_when_nothing_changed_since() {
        assert!(unchanged(3, 3));
        assert!(!unchanged(3, 4));
    }

    #[test]
    fn any_pixel_below_full_alpha_counts_as_transparency() {
        assert!(!has_transparency(&[255, 255, 255, 255, 0, 0, 0, 255]));
        assert!(has_transparency(&[0, 0, 0, 0]));
        assert!(has_transparency(&[1, 2, 3, 254]));
        assert!(!has_transparency(&[]));
    }
}
