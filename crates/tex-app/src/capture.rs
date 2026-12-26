//! Runs the capture commands of the popup.

use std::time::Duration;

use tex_clipboard::keeps_screenshot;
use tex_platform::{
    capture_all_monitors, capture_monitor, open_path, primary_work_area, set_transitions,
    wait_for_compositor, write_screenshot,
};

use crate::app::{self, with_app};
use crate::capture_cmd::Command;
use crate::clipboard_client::Command as ClipboardCommand;
use crate::{
    Popup, close_popup, hud, popup_hwnd, reopen_after_failure, row_at_index, with_history,
};

const TOAST_FAILED: i32 = 5;
/// A little more than the life of the notice, which must not be in the picture.
const WARNING_TIME: Duration = Duration::from_millis(1500);

/// How long the notice that a region will not be saved shows before the capture opens: `None`,
/// without the notice, when the history keeps it or the user was already `warned`. The whole
/// screen only tells afterwards.
fn warning(command: Command, keeps: bool, warned: bool) -> Option<Duration> {
    (command == Command::Region && !keeps && !warned).then_some(WARNING_TIME)
}

/// What the user is told once a capture ran.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    /// The Windows tool is open and shows the rest.
    Quiet,
    Notice(hud::Message),
    /// The popup opens again with [`TOAST_FAILED`].
    Failed,
}

/// `done`: the Windows tool opened, or the picture is on the clipboard.
fn outcome(command: Command, done: bool) -> Outcome {
    match (command, done) {
        (_, false) => Outcome::Failed,
        (Command::Region, true) => Outcome::Quiet,
        (_, true) => Outcome::Notice(hud::Message::ImageCopied),
    }
}

/// Enter, a double click or the panel on a capture command. It closes the popup and waits on a
/// thread until the popup is off the screen. A region then goes to the Windows snipping bar. The
/// other two are copied and sent to the history, which answers later ([`tell_saved`]). The full
/// screen is the monitor of the window that was in front, or the popup's when there was none.
pub fn run(popup: &Popup, index: i32) {
    let Some(command) =
        row_at_index(popup, index).and_then(|row| Command::from_index(row.capture_cmd))
    else {
        return;
    };
    let area = with_app(|app| {
        let front = app.window_target.as_ref().map(|(_, info)| info.area);
        front.or(app.hud_area)
    })
    .or_else(primary_work_area);
    let wait = warning(command, keeps(), with_app(|app| app.capture_warned));
    let window = popup_hwnd(popup);
    if let Some(window) = window {
        set_transitions(window, false);
    }
    close_popup(popup);
    if wait.is_some() {
        with_app(|app| app.capture_warned = true);
        hud::show(hud::Message::WillNotSave);
    }
    std::thread::spawn(move || {
        std::thread::sleep(wait.unwrap_or_default());
        wait_for_compositor();
        let dib = match command {
            Command::Region => None,
            Command::FullScreen => area.and_then(|area| capture_monitor(&area).ok()),
            Command::AllMonitors => capture_all_monitors().ok(),
        };
        let shot = dib.filter(|dib| write_screenshot(dib).is_ok());
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(window) = window {
                set_transitions(window, true);
            }
            let done = if command == Command::Region {
                if wait.is_none() {
                    with_history(|history| history.client.expect_capture());
                }
                open_path("ms-screenclip:").is_ok()
            } else {
                shot.is_some()
            };
            match outcome(command, done) {
                Outcome::Quiet => {}
                Outcome::Notice(message) => hud::show(message),
                Outcome::Failed => reopen_after_failure(TOAST_FAILED),
            }
            if let Some(dib) = shot {
                with_history(|history| history.client.send(ClipboardCommand::Screenshot(dib)));
            }
        });
    });
}

/// Whether the history is there and keeps the pictures of the screen under the current settings.
fn keeps() -> bool {
    with_app(|app| keeps_screenshot(&app::client_settings(&app.settings).capture))
        && with_history(|history| history.unavailable.is_empty())
}

/// Warns again the next time captures stop being saved.
pub fn settings_changed() {
    if keeps() {
        with_app(|app| app.capture_warned = false);
    }
}

/// The history's answer about a picture that is already on the clipboard: the notice of the copy
/// only changes when it was not saved.
pub fn tell_saved(saved: bool) {
    if !saved {
        hud::show(hud::Message::ImageNotSaved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copied_screen_is_told_and_a_failure_reopens_the_popup() {
        let copied = Outcome::Notice(hud::Message::ImageCopied);
        assert_eq!(outcome(Command::FullScreen, true), copied);
        assert_eq!(outcome(Command::AllMonitors, true), copied);
        assert_eq!(outcome(Command::Region, true), Outcome::Quiet);
        for command in crate::capture_cmd::ALL {
            assert_eq!(outcome(command, false), Outcome::Failed);
        }
    }

    #[test]
    fn only_a_region_that_will_not_be_saved_warns_and_only_once() {
        assert_eq!(warning(Command::Region, false, false), Some(WARNING_TIME));
        assert_eq!(warning(Command::Region, false, true), None);
        assert_eq!(warning(Command::Region, true, false), None);
        assert_eq!(warning(Command::FullScreen, false, false), None);
        assert_eq!(warning(Command::AllMonitors, false, false), None);
    }
}
