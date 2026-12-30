use std::cell::RefCell;

use slint::{ComponentHandle, PhysicalPosition, PlatformError, Timer};
use tex_platform::{WorkArea, hud_style, primary_work_area, shape_round_window};

use crate::app::with_app;
use crate::passive;
use crate::placement::{hud_origin, physical};
use crate::{Artwork, HudWindow, Tokens};

const HEIGHT: f32 = 36.0;

thread_local! {
    static HUD: RefCell<Option<HudWindow>> = const { RefCell::new(None) };
    static POLLER: Timer = Timer::default();
}

pub fn create() -> Result<(), PlatformError> {
    let hud = passive::create(HudWindow::new)?;
    hud.on_expired(hide);
    HUD.with_borrow_mut(|slot| *slot = Some(hud));
    Ok(())
}

/// What the pill says; the number is the `kind` of `HudWindow`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    Copied = 0,
    ImageCopied = 1,
    CaptureFailed = 2,
}

impl Message {
    /// Whether it shows even with the copy notices off: it tells of something that did not happen.
    fn is_warning(self) -> bool {
        matches!(self, Message::CaptureFailed)
    }
}

/// Shows the pill over the monitor where the popup was, without taking the focus.
pub fn show(message: Message) {
    if !message.is_warning() && !with_app(|app| app.settings.general.copy_hud) {
        return;
    }
    let Some(area) = with_app(|app| app.hud_area).or_else(primary_work_area) else {
        return;
    };
    hide();
    HUD.with_borrow(|slot| {
        let Some(hud) = slot else {
            return;
        };
        apply_theme(hud);
        hud.set_kind(message as i32);
        let scale = area.scale;
        let width = physical(hud.get_pill_width(), scale);
        let height = physical(HEIGHT, scale);
        place(hud, &area, width, height);
        if hud.show().is_err() {
            return;
        }
        if !settle(hud, &area) {
            passive::settle(
                &POLLER,
                move || HUD.with_borrow(|slot| slot.as_ref().is_none_or(|hud| settle(hud, &area))),
                hide,
            );
        }
    });
}

/// Hides the pill at once and forgets what it waited for.
pub fn hide() {
    POLLER.with(Timer::stop);
    HUD.with_borrow(|slot| {
        if let Some(hud) = slot {
            hud.set_shown(false);
            let _ = hud.hide();
        }
    });
}

/// Whether the pill is on the screen.
pub fn visible() -> bool {
    HUD.with_borrow(|slot| slot.as_ref().is_some_and(|hud| hud.window().is_visible()))
}

/// Styles the window once it has a handle, then starts its life. `false` while it has none.
fn settle(hud: &HudWindow, area: &WorkArea) -> bool {
    let Some(hwnd) = crate::window_hwnd(hud.window()) else {
        return false;
    };
    let scale = hud.window().scale_factor();
    let width = physical(hud.get_pill_width(), scale);
    let height = physical(HEIGHT, scale);
    place(hud, area, width, height);
    hud_style(hwnd);
    shape_round_window(hwnd, width, height, height / 2);
    hud.set_shown(false);
    hud.set_shown(true);
    true
}

fn place(hud: &HudWindow, area: &WorkArea, width: i32, height: i32) {
    let (x, y) = hud_origin(area, width, height);
    hud.window().set_position(PhysicalPosition::new(x, y));
}

fn apply_theme(hud: &HudWindow) {
    passive::apply_theme(&hud.global::<Tokens>(), &hud.global::<Artwork>());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_failed_capture_shows_with_the_copy_notices_off() {
        assert!(!Message::Copied.is_warning());
        assert!(!Message::ImageCopied.is_warning());
        assert!(Message::CaptureFailed.is_warning());
    }
}
