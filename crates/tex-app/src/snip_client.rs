//! Tex's own screen capture: the frozen screen with its bar, the countdown and the preview. It
//! runs on the UI thread; the copy runs on a thread and comes back to the UI thread.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::rc::Rc;
use std::thread;

use slint::{ComponentHandle, PhysicalPosition, Timer};
use tex_clipboard::{Rgba, encode_png, rgba_to_dib, thumbnail};
use tex_platform::{
    FrozenScreen, Shot, SnipColors, SnipEvent, SnipMode, SnipOverlay, WorkArea, foreground_window,
    lock_foreground, monitor_frame, primary_work_area, restore_foreground, wait_for_compositor,
    work_area_under_cursor, write_image, write_screenshot,
};
use tex_snip::Picture;

use crate::clipboard_client::Command as ClipboardCommand;
use crate::editor_client;
use crate::placement::{bar_origin, hud_origin, physical, preview_origin};
use crate::{
    Artwork, SnipBar, SnipCountdown, SnipPreview, Tokens, hud, passive, rgba_image, with_history,
};

const PREVIEW_PIXELS: u32 = 560;
const COUNTDOWN_HEIGHT: f32 = 36.0;
const COLORS: SnipColors = SnipColors {
    line: 0x2E9E3F,
    label: 0x2A2117,
    label_ink: 0xFFFAEC,
};

thread_local! {
    static SESSION: RefCell<Session> = RefCell::new(Session::default());
    static POLL: Timer = Timer::default();
}

/// Where a capture is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Closed,
    /// Waiting for the windows of Tex to leave the screen before the screen is frozen.
    Waiting,
    /// Counting down a delay, with the frozen screen not up yet.
    Counting,
    Open,
}

/// What moves a capture from one phase to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Key,
    Delay,
    CountdownDone,
    Opened,
    Ended,
}

/// The state table: a key starts a capture from `Closed`, a delay counts from `Open`, and the
/// capture ends the same way however it ends.
pub fn next(phase: Phase, input: Input) -> Phase {
    match (phase, input) {
        (Phase::Closed, Input::Key) => Phase::Waiting,
        (Phase::Open, Input::Delay) => Phase::Counting,
        (Phase::Counting, Input::CountdownDone) => Phase::Waiting,
        (Phase::Waiting, Input::Opened) => Phase::Open,
        (_, Input::Ended) => Phase::Closed,
        (phase, _) => phase,
    }
}

/// What the snip key does in each phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Begin,
    Cancel,
    Ignore,
}

pub fn key_action(phase: Phase) -> Key {
    match phase {
        Phase::Closed => Key::Begin,
        Phase::Counting => Key::Cancel,
        Phase::Waiting | Phase::Open => Key::Ignore,
    }
}

struct Preview {
    window: Rc<SnipPreview>,
    picture: Picture,
    number: u64,
}

/// What a copy sent to the history is for. The history answers in the order the copies were
/// sent, so the queue says which window to tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    Preview(u64),
    Editor(u64),
}

struct Session {
    phase: Phase,
    mode: SnipMode,
    number: u64,
    next_id: u64,
    overlay_id: u64,
    overlay: Option<Rc<SnipOverlay>>,
    bar: Option<Rc<SnipBar>>,
    countdown: Option<SnipCountdown>,
    preview: Option<Preview>,
    back: isize,
    area: Option<WorkArea>,
    /// The copies sent to the history, whose answers come back in order.
    pending: VecDeque<Pending>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            phase: Phase::Closed,
            mode: SnipMode::Rectangle,
            number: 0,
            next_id: 0,
            overlay_id: 0,
            overlay: None,
            bar: None,
            countdown: None,
            preview: None,
            back: 0,
            area: None,
            pending: VecDeque::new(),
        }
    }
}

fn with_session<R>(f: impl FnOnce(&mut Session) -> R) -> R {
    SESSION.with_borrow_mut(f)
}

fn phase() -> Phase {
    with_session(|session| session.phase)
}

fn advance(input: Input) {
    with_session(|session| session.phase = next(session.phase, input));
}

/// Starts a capture from the snip key, over whatever is on the screen, Tex's popup and history
/// included. With `from_popup`, a popup command that has closed the popup starts it: the command
/// replaces a running countdown, where the key only cancels it.
pub fn start(from_popup: bool) {
    if !from_popup {
        match key_action(phase()) {
            Key::Ignore => return,
            Key::Cancel => return cancel_countdown(),
            Key::Begin => {}
        }
    }
    match phase() {
        Phase::Open => return,
        Phase::Counting => cancel_countdown(),
        _ => {}
    }
    advance(Input::Key);
    open_after_hiding();
}

fn open_after_hiding() {
    if hide_transients() {
        after_compositor(open_now);
    } else {
        open_now();
    }
}

fn after_compositor(then: fn()) {
    thread::spawn(move || {
        wait_for_compositor();
        let _ = slint::invoke_from_event_loop(then);
    });
}

/// Takes down the preview, the countdown and the copy notice, so the frozen screen does not show
/// them. `true` when one of them was on the screen.
fn hide_transients() -> bool {
    let (preview, countdown) =
        with_session(|session| (session.preview.take(), session.countdown.take()));
    let visible = preview.is_some() || countdown.is_some() || hud::visible();
    close_preview_window(preview);
    close_window(countdown.as_ref());
    hud::hide();
    visible
}

/// Closes a window for good. Slint keeps a window that is still shown alive, on the screen, even
/// after its last handle is dropped.
fn close_window<C: ComponentHandle>(window: Option<&C>) {
    if let Some(window) = window {
        let _ = window.hide();
    }
}

fn close_preview_window(preview: Option<Preview>) {
    close_window(preview.as_ref().map(|preview| &*preview.window));
}

fn open_now() {
    let mode = with_session(|session| session.mode);
    let back = crate::tex_window_behind().unwrap_or_else(foreground_window);
    let Some(area) = work_area_under_cursor().or_else(primary_work_area) else {
        return fail();
    };
    let Ok(screen) = FrozenScreen::take() else {
        return fail();
    };
    let id = with_session(|session| {
        session.next_id += 1;
        session.next_id
    });
    lock_foreground(false);
    let Ok(overlay) = SnipOverlay::open(screen, mode, COLORS, move |event| {
        let _ = slint::invoke_from_event_loop(move || overlay_event(id, event));
    }) else {
        return fail();
    };
    let Ok(bar) = passive::create(SnipBar::new) else {
        return fail();
    };
    bar.set_mode(mode_index(mode));
    bar.on_mode_picked(choose_mode);
    bar.on_full_screen_picked(full_screen);
    bar.on_delay_picked(|seconds| {
        let _ = slint::invoke_from_event_loop(move || countdown(seconds));
    });
    bar.on_cancel_picked(|| {
        let _ = slint::invoke_from_event_loop(|| cancel(false));
    });
    passive::apply_theme(&bar.global::<Tokens>(), &bar.global::<Artwork>());
    let bar = Rc::new(bar);
    with_session(|session| {
        session.back = back;
        session.area = Some(area);
        session.overlay_id = id;
        session.overlay = Some(Rc::new(overlay));
        session.bar = Some(Rc::clone(&bar));
        session.phase = next(session.phase, Input::Opened);
    });
    show_bar(&bar, &area);
}

fn fail() {
    advance(Input::Ended);
    hud::show(hud::Message::CaptureFailed);
}

fn show_bar(bar: &SnipBar, area: &WorkArea) {
    let monitor = monitor_frame(area).unwrap_or_else(|_| area.rect());
    let width = physical(bar.get_bar_width(), area.scale);
    let height = physical(bar.get_bar_height(), area.scale);
    let (x, y) = bar_origin(&monitor, area.scale, width);
    bar.window().set_position(PhysicalPosition::new(x, y));
    if bar.show().is_err() {
        return;
    }
    passive::style_shown(
        &POLL,
        bar,
        false,
        (width, height),
        physical(bar.get_corner(), area.scale),
    );
}

fn overlay_event(id: u64, event: SnipEvent) {
    if with_session(|session| session.overlay_id != id) {
        return;
    }
    match event {
        SnipEvent::Dragging(dragging) => {
            let (bar, area) = with_session(|session| (session.bar.clone(), session.area));
            if let (Some(bar), Some(area)) = (bar, area) {
                if dragging {
                    let _ = bar.hide();
                } else {
                    show_bar(&bar, &area);
                }
            }
        }
        SnipEvent::Mode(mode) => {
            let bar = with_session(|session| {
                session.mode = mode;
                session.bar.clone()
            });
            if let Some(bar) = bar {
                bar.set_mode(mode_index(mode));
            }
        }
        SnipEvent::FullScreen => full_screen(),
        SnipEvent::Done(shot) => finish(shot),
        SnipEvent::Cancelled { focus_lost } => cancel(focus_lost),
    }
}

fn choose_mode(index: i32) {
    let mode = mode_from(index);
    let overlay = with_session(|session| {
        session.mode = mode;
        session.overlay.clone()
    });
    if let Some(overlay) = overlay {
        overlay.set_mode(mode);
    }
}

fn full_screen() {
    let (overlay, area) = with_session(|session| (session.overlay.clone(), session.area));
    let (Some(overlay), Some(area)) = (overlay, area) else {
        return;
    };
    overlay.finish(monitor_frame(&area).unwrap_or_else(|_| area.rect()));
}

/// Ends the frozen screen without a capture. When another window took the focus, that window keeps
/// it.
fn cancel(focus_lost: bool) {
    if phase() != Phase::Open {
        return;
    }
    advance(Input::Ended);
    teardown_overlay(!focus_lost);
}

/// Closes the frozen screen and its bar, and gives the foreground back when `give_back`.
fn teardown_overlay(give_back: bool) -> Option<WorkArea> {
    let (overlay, bar, back, area) = with_session(|session| {
        session.overlay_id = 0;
        (
            session.overlay.take(),
            session.bar.take(),
            session.back,
            session.area.take(),
        )
    });
    close_window(bar.as_deref());
    drop(overlay);
    if give_back {
        restore_foreground(back);
    }
    area
}

fn finish(shot: Shot) {
    advance(Input::Ended);
    let Some(area) = teardown_overlay(true).or_else(primary_work_area) else {
        return;
    };
    let freeform = shot.freeform;
    let picture = shot.picture;
    thread::spawn(move || {
        let image = to_rgba(picture);
        let thumbnail = preview_thumbnail(&image);
        let copied = copy(&image, freeform);
        let picture = to_picture(image);
        let _ = slint::invoke_from_event_loop(move || match copied {
            Ok(()) => show_preview(picture, thumbnail, area),
            Err(_) => hud::show(hud::Message::CaptureFailed),
        });
    });
}

/// A screen picture goes to the clipboard as a DIB. A picture with transparency (a freeform
/// capture, or an edited one) goes as a DIB over white and as a PNG that keeps it.
pub fn copy(image: &Rgba, transparent: bool) -> io::Result<()> {
    if transparent {
        let white = to_rgba(to_picture(image.clone()).over_white());
        write_image(&rgba_to_dib(&white), &encode_png(image))
    } else {
        write_screenshot(&rgba_to_dib(image))
    }
}

/// The small picture the preview shows, made on the copy thread.
pub fn preview_thumbnail(image: &Rgba) -> Rgba {
    thumbnail(image, PREVIEW_PIXELS)
}

pub fn to_picture(image: Rgba) -> Picture {
    Picture {
        width: image.width,
        height: image.height,
        pixels: image.pixels,
    }
}

pub fn to_rgba(picture: Picture) -> Rgba {
    Rgba {
        width: picture.width,
        height: picture.height,
        pixels: picture.pixels,
    }
}

/// Shows the preview of a picture that was just copied, and sends it to the history. The answer
/// of the history comes back to [`saved`].
pub fn show_preview(picture: Picture, thumbnail: Rgba, area: WorkArea) {
    let copy = Rgba {
        width: picture.width,
        height: picture.height,
        pixels: picture.pixels.clone(),
    };
    let number = with_session(|session| {
        session.number += 1;
        session.number
    });
    send_to_history(copy, Pending::Preview(number));
    close_preview();
    let Ok(window) = passive::create(SnipPreview::new) else {
        return;
    };
    passive::apply_theme(&window.global::<Tokens>(), &window.global::<Artwork>());
    let window = Rc::new(window);
    window.set_picture(rgba_image(&thumbnail));
    window.on_clicked(|| {
        let _ = slint::invoke_from_event_loop(preview_clicked);
    });
    window.on_closed(|| {
        let _ = slint::invoke_from_event_loop(close_preview);
    });
    window.on_expired(|| {
        let _ = slint::invoke_from_event_loop(close_preview);
    });
    let scale = area.scale;
    let width = physical(window.get_card_width(), scale);
    let height = physical(window.get_card_height(), scale);
    let (x, y) = preview_origin(&area, width, height);
    window.window().set_position(PhysicalPosition::new(x, y));
    if window.show().is_err() {
        return;
    }
    passive::style_shown(
        &POLL,
        &*window,
        false,
        (width, height),
        physical(window.get_corner(), scale),
    );
    with_session(|session| {
        session.preview = Some(Preview {
            window,
            picture,
            number,
        })
    });
}

/// Sends a picture to the clipboard worker, which keeps it in the history when the rules allow.
fn send_to_history(image: Rgba, pending: Pending) {
    with_session(|session| session.pending.push_back(pending));
    with_history(|history| history.client.send(ClipboardCommand::Screenshot(image)));
}

/// A copy the editor made to the clipboard goes to the history too; its answer comes back as
/// [`saved`] for `copy`.
pub fn send_copy(image: Rgba, copy: u64) {
    send_to_history(image, Pending::Editor(copy));
}

/// The history's answer for the picture of the screen: a picture it did not keep says so in the
/// preview that shows it, and in the editor when that made the copy.
pub fn saved(saved: bool) {
    let answer = with_session(|session| session.pending.pop_front());
    match answer {
        Some(Pending::Preview(number)) => {
            let window = with_session(|session| {
                session
                    .preview
                    .as_ref()
                    .filter(|preview| preview.number == number)
                    .map(|preview| Rc::clone(&preview.window))
            });
            if let (false, Some(window)) = (saved, window) {
                window.set_not_saved(true);
            }
        }
        Some(Pending::Editor(copy)) if !saved => editor_client::not_saved(copy),
        _ => {}
    }
}

fn preview_clicked() {
    let preview = with_session(|session| session.preview.take());
    if let Some(Preview {
        window, picture, ..
    }) = preview
    {
        close_window(Some(&*window));
        open_editor(picture);
    }
}

fn close_preview() {
    let preview = with_session(|session| session.preview.take());
    close_preview_window(preview);
}

fn open_editor(picture: Picture) {
    editor_client::open(picture);
}

/// Delay button: the frozen screen closes and a countdown runs, then the screen freezes again in
/// the same mode.
fn countdown(seconds: i32) {
    if phase() != Phase::Open {
        return;
    }
    advance(Input::Delay);
    let Some(area) = teardown_overlay(true) else {
        return cancel_countdown();
    };
    let Ok(window) = passive::create(SnipCountdown::new) else {
        return cancel_countdown();
    };
    passive::apply_theme(&window.global::<Tokens>(), &window.global::<Artwork>());
    window.set_seconds(seconds);
    window.on_finished(|| {
        let _ = slint::invoke_from_event_loop(countdown_done);
    });
    let width = physical(window.get_pill_width(), area.scale);
    let height = physical(COUNTDOWN_HEIGHT, area.scale);
    let (x, y) = hud_origin(&area, width, height);
    window.window().set_position(PhysicalPosition::new(x, y));
    if window.show().is_err() {
        return cancel_countdown();
    }
    passive::style_shown(&POLL, &window, true, (width, height), height / 2);
    with_session(|session| session.countdown = Some(window));
}

fn countdown_done() {
    if phase() != Phase::Counting {
        return;
    }
    let countdown = with_session(|session| session.countdown.take());
    close_window(countdown.as_ref());
    advance(Input::CountdownDone);
    open_after_hiding();
}

/// Cancels a countdown: the snip key does this while it runs.
fn cancel_countdown() {
    advance(Input::Ended);
    let countdown = with_session(|session| session.countdown.take());
    close_window(countdown.as_ref());
}

fn mode_index(mode: SnipMode) -> i32 {
    match mode {
        SnipMode::Rectangle => 0,
        SnipMode::Freeform => 1,
        SnipMode::Window => 2,
    }
}

fn mode_from(index: i32) -> SnipMode {
    match index {
        1 => SnipMode::Freeform,
        2 => SnipMode::Window,
        _ => SnipMode::Rectangle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_snip_key_starts_a_capture_only_when_nothing_runs() {
        assert_eq!(key_action(Phase::Closed), Key::Begin);
        assert_eq!(key_action(Phase::Waiting), Key::Ignore);
        assert_eq!(key_action(Phase::Open), Key::Ignore);
        assert_eq!(key_action(Phase::Counting), Key::Cancel);
    }

    #[test]
    fn a_countdown_starts_from_the_open_screen_and_ends_in_a_capture() {
        assert_eq!(next(Phase::Closed, Input::Delay), Phase::Closed);
        assert_eq!(next(Phase::Open, Input::Delay), Phase::Counting);
        assert_eq!(next(Phase::Counting, Input::CountdownDone), Phase::Waiting);
        assert_eq!(next(Phase::Waiting, Input::Opened), Phase::Open);
    }

    #[test]
    fn a_capture_ends_closed_however_it_ends() {
        for phase in [Phase::Waiting, Phase::Open, Phase::Counting] {
            assert_eq!(next(phase, Input::Ended), Phase::Closed);
        }
        assert_eq!(next(Phase::Closed, Input::Ended), Phase::Closed);
        assert_eq!(next(Phase::Open, Input::Key), Phase::Open);
    }

    #[test]
    fn the_bar_buttons_pick_the_modes_in_order() {
        assert_eq!(mode_index(SnipMode::Rectangle), 0);
        assert_eq!(mode_index(SnipMode::Freeform), 1);
        assert_eq!(mode_index(SnipMode::Window), 2);
        assert_eq!(
            mode_from(mode_index(SnipMode::Freeform)),
            SnipMode::Freeform
        );
        assert_eq!(mode_from(7), SnipMode::Rectangle);
    }

    #[test]
    fn a_picture_keeps_its_pixels_through_the_history_format() {
        let picture = Picture {
            width: 2,
            height: 1,
            pixels: vec![1, 2, 3, 4, 5, 6, 7, 8],
        };
        let image = to_rgba(picture.clone());
        assert_eq!(to_picture(image), picture);
    }
}
