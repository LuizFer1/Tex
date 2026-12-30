#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{
    LocalTime, SingleInstance, hud_style, local_time, lock_foreground, open_locked, open_path,
    open_path_as_admin, passive_style, primary_work_area, restore_foreground, reveal_in_folder,
    round_corners, shape_round_window, shape_tabbed_window, system_animations,
    system_uses_dark_theme, take_foreground, user_language, work_area_under_cursor,
};
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
pub use clipboard::{
    Clip, ClipFormats, ClipboardWatcher, Payload, foreground_window, paste_into, write_image,
    write_screenshot, write_text,
};
#[cfg(windows)]
mod dpapi;
#[cfg(windows)]
pub use dpapi::{protect, unprotect};
#[cfg(windows)]
mod http;
#[cfg(windows)]
pub use http::http_get;
#[cfg(windows)]
mod file;
#[cfg(windows)]
pub use file::{pick_file, pick_save};
#[cfg(windows)]
mod icon;
#[cfg(windows)]
pub use icon::{IconPixels, app_icon, init_icon_thread};
#[cfg(windows)]
mod folder;
#[cfg(windows)]
pub use folder::pick_folder;
#[cfg(windows)]
mod screen;
#[cfg(windows)]
pub use screen::{
    capture_all_monitors, capture_monitor, monitor_frame, set_transitions, wait_for_compositor,
};
#[cfg(windows)]
mod snip;
#[cfg(windows)]
pub use snip::{FrozenScreen, Offscreen, Shot, SnipColors, SnipEvent, SnipMode, SnipOverlay};
#[cfg(windows)]
mod store;
#[cfg(windows)]
pub use store::{STORE_PREFIX, StoreApp, store_apps};
#[cfg(windows)]
mod system;
#[cfg(windows)]
pub use system::{BinInfo, SystemAction, hibernate_allowed, recycle_bin, run_system};
#[cfg(windows)]
mod window;
#[cfg(windows)]
pub use window::{
    WindowInfo, maximize_window, monitors, place_window, restore_window, visible_windows,
    window_info,
};
#[cfg(windows)]
mod winkey;
#[cfg(windows)]
pub use winkey::{KeyActions, WinKeyHook, catch_windows_key, stop_raw_keyboard};

#[cfg(windows)]
mod save;
#[cfg(windows)]
pub use save::replace_file;

#[cfg(not(windows))]
compile_error!("tex-platform only supports Windows for now");

/// Usable area of a monitor (screen minus taskbar) in physical pixels, with its DPI scale (1.0 = 96 DPI).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkArea {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

impl WorkArea {
    pub fn rect(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            w: self.width as i32,
            h: self.height as i32,
        }
    }
}

pub use tex_snip::Rect;
