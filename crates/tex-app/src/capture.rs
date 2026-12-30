//! Runs the capture commands of the popup.

use tex_clipboard::{Rgba, dib_to_rgba};
use tex_platform::{
    WorkArea, capture_all_monitors, capture_monitor, primary_work_area, set_transitions,
    wait_for_compositor, write_screenshot,
};

use crate::app::with_app;
use crate::capture_cmd::Command;
use crate::snip_client::{self, preview_thumbnail, to_picture};
use crate::{Popup, close_popup, popup_hwnd, reopen_after_failure, row_at_index};

const TOAST_FAILED: i32 = 5;

/// Enter, a double click or the panel on a capture command. The region is Tex's own selection,
/// which opens once the popup is off the screen. The full screen and all monitors are copied and
/// shown in the preview. The full screen is the monitor of the window that was in front, or the
/// popup's when there was none.
pub fn run(popup: &Popup, index: i32) {
    let Some(command) =
        row_at_index(popup, index).and_then(|row| Command::from_index(row.capture_cmd))
    else {
        return;
    };
    if command == Command::Region {
        return leave_for_region(popup);
    }
    let area = with_app(|app| {
        let front = app.window_target.as_ref().map(|(_, info)| info.area);
        front.or(app.hud_area)
    })
    .or_else(primary_work_area);
    let window = popup_hwnd(popup);
    if let Some(window) = window {
        set_transitions(window, false);
    }
    close_popup(popup);
    std::thread::spawn(move || {
        wait_for_compositor();
        let shot = area.and_then(|area| {
            let image = grab(command, area)?;
            let thumbnail = preview_thumbnail(&image);
            Some((image, thumbnail, area))
        });
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(window) = window {
                set_transitions(window, true);
            }
            match shot {
                Some((image, thumbnail, area)) => {
                    snip_client::show_preview(to_picture(image), thumbnail, area);
                }
                None => reopen_after_failure(TOAST_FAILED),
            }
        });
    });
}

/// Closes the popup for a region capture without its transition, and starts the frozen screen
/// once the compositor has drawn the screen without it.
fn leave_for_region(popup: &Popup) {
    let window = popup_hwnd(popup);
    if let Some(window) = window {
        set_transitions(window, false);
    }
    close_popup(popup);
    std::thread::spawn(move || {
        wait_for_compositor();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(window) = window {
                set_transitions(window, true);
            }
            snip_client::start(true);
        });
    });
}

/// Copies the full screen or every monitor to the clipboard and returns the picture.
fn grab(command: Command, area: WorkArea) -> Option<Rgba> {
    let dib = match command {
        Command::FullScreen => capture_monitor(&area).ok()?,
        _ => capture_all_monitors().ok()?,
    };
    write_screenshot(&dib).ok()?;
    dib_to_rgba(&dib)
}
