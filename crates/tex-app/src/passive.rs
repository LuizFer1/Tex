//! Windows that show without taking the focus: the copy notice, the capture bar, the preview and
//! the countdown. winit activates a new window unless told not to, and resets a window's styles
//! whenever it shows it, so these are created inactive and styled again after each show.

use std::cell::Cell;
use std::thread::LocalKey;
use std::time::Duration;

use slint::language::ColorScheme;
use slint::winit_030::winit::window::WindowLevel;
use slint::{ComponentHandle, PlatformError, Timer, TimerMode};
use tex_platform::{passive_style, shape_round_window};

use crate::app::{self, with_app};
use crate::{Artwork, Tokens};

const POLL: Duration = Duration::from_millis(10);
const MAX_POLLS: u32 = 20;

thread_local! {
    static CREATING: Cell<bool> = const { Cell::new(false) };
}

/// Picks the winit backend. A window made by [`create`] is created inactive, the only way winit
/// lets a window appear without taking the focus.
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

/// Makes a window with `make`, created inactive, and stops the raw keyboard input that would
/// keep the keyboard hook from seeing the keys while a window of Tex has the focus.
pub fn create<C>(make: impl FnOnce() -> Result<C, PlatformError>) -> Result<C, PlatformError> {
    CREATING.set(true);
    let window = make();
    CREATING.set(false);
    let window = window?;
    tex_platform::stop_raw_keyboard();
    Ok(window)
}

/// Runs `ready` every 10 ms until it returns true, and `give_up` once 20 tries passed without it.
/// `poller` is a timer the caller keeps for this wait.
pub fn settle(
    poller: &'static LocalKey<Timer>,
    mut ready: impl FnMut() -> bool + 'static,
    mut give_up: impl FnMut() + 'static,
) {
    let tries = Cell::new(0u32);
    poller.with(|timer| {
        timer.start(TimerMode::Repeated, POLL, move || {
            tries.set(tries.get() + 1);
            if ready() {
                poller.with(Timer::stop);
            } else if tries.get() >= MAX_POLLS {
                poller.with(Timer::stop);
                give_up();
            }
        });
    });
}

/// Styles a window that was just shown, once it has a handle: passive, or click-through with
/// `click_through`, and cut to a rounded rectangle of `size` physical pixels.
pub fn style_shown<C: ComponentHandle + 'static>(
    poller: &'static LocalKey<Timer>,
    component: &C,
    click_through: bool,
    size: (i32, i32),
    radius: i32,
) {
    if style(component.window(), click_through, size, radius) {
        return;
    }
    let weak = component.as_weak();
    settle(
        poller,
        move || {
            weak.upgrade()
                .is_some_and(|component| style(component.window(), click_through, size, radius))
        },
        || {},
    );
}

fn style(window: &slint::Window, click_through: bool, size: (i32, i32), radius: i32) -> bool {
    let Some(hwnd) = crate::window_hwnd(window) else {
        return false;
    };
    passive_style(hwnd, click_through);
    shape_round_window(hwnd, size.0, size.1, radius);
    true
}

/// Gives a window the design, theme and motion the other windows have.
pub fn apply_theme(tokens: &Tokens<'_>, artwork: &Artwork<'_>) {
    let scheme = app::color_scheme(with_app(|app| {
        app.theme_preview.unwrap_or(app.settings.general.theme)
    }));
    crate::apply_design(
        tokens,
        artwork,
        crate::active_design(),
        scheme == ColorScheme::Dark,
        crate::active_motion(),
    );
}
