use std::cell::{Cell, RefCell};
use std::time::Duration;

use slint::language::ColorScheme;
use slint::winit_030::winit::window::WindowLevel;
use slint::{ComponentHandle, PhysicalPosition, PlatformError, Timer, TimerMode};
use tex_platform::{WorkArea, hud_style, primary_work_area, shape_round_window};

use crate::app::{self, with_app};
use crate::placement::{hud_origin, physical};
use crate::{Artwork, HudWindow, Tokens};

const HEIGHT: f32 = 36.0;
const POLL: Duration = Duration::from_millis(10);
const MAX_POLLS: u32 = 20;

thread_local! {
    static CREATING: Cell<bool> = const { Cell::new(false) };
    static HUD: RefCell<Option<HudWindow>> = const { RefCell::new(None) };
    static POLLER: Timer = Timer::default();
}

/// Picks the winit backend. A window made while [`create`] runs is created inactive, which is
/// the only way winit lets a window appear without taking the focus.
pub fn select_backend() -> Result<(), PlatformError> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| {
            if CREATING.get() {
                attributes
                    .with_active(false)
                    .with_window_level(WindowLevel::AlwaysOnTop)
            } else {
                attributes
            }
        })
        .select()
}

pub fn create() -> Result<(), PlatformError> {
    CREATING.set(true);
    let hud = HudWindow::new();
    CREATING.set(false);
    let hud = hud?;
    hud.on_expired(hide);
    HUD.with_borrow_mut(|slot| *slot = Some(hud));
    Ok(())
}

/// What the pill says; the number is the `kind` of `HudWindow`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    Copied = 0,
    ImageCopied = 1,
    ImageNotSaved = 2,
    WillNotSave = 3,
}

impl Message {
    /// Whether it shows even with the copy notices off: it tells of something missing.
    fn is_warning(self) -> bool {
        matches!(self, Message::ImageNotSaved | Message::WillNotSave)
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
            let tries = Cell::new(1);
            POLLER.with(|timer| {
                timer.start(TimerMode::Repeated, POLL, move || {
                    tries.set(tries.get() + 1);
                    let done =
                        HUD.with_borrow(|slot| slot.as_ref().is_none_or(|hud| settle(hud, &area)));
                    if done || tries.get() >= MAX_POLLS {
                        POLLER.with(Timer::stop);
                        if !done {
                            hide();
                        }
                    }
                });
            });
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
    let scheme = app::color_scheme(with_app(|app| {
        app.theme_preview.unwrap_or(app.settings.general.theme)
    }));
    crate::apply_design(
        &hud.global::<Tokens>(),
        &hud.global::<Artwork>(),
        crate::active_design(),
        scheme == ColorScheme::Dark,
        crate::active_motion(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_warnings_show_with_the_copy_notices_off() {
        assert!(!Message::Copied.is_warning());
        assert!(!Message::ImageCopied.is_warning());
        assert!(Message::ImageNotSaved.is_warning());
        assert!(Message::WillNotSave.is_warning());
    }
}
