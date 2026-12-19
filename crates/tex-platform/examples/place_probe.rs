//! Manual check of `tex_platform`'s window calls.
//!
//! `cargo run -p tex-platform --example place_probe` lists the visible windows and the monitors.
//! `-- --move-notepad` also moves the first Notepad window to the left half of its work area,
//! then back to where it was.

use tex_platform::{Rect, WindowInfo, monitors, place_window, window_info};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, TRUE};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::EnumWindows;

unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> BOOL {
    unsafe { &mut *(list as *mut Vec<isize>) }.push(hwnd as isize);
    TRUE
}

fn windows() -> Vec<(isize, WindowInfo)> {
    let mut handles: Vec<isize> = Vec::new();
    unsafe { EnumWindows(Some(collect), &mut handles as *mut Vec<isize> as LPARAM) };
    handles
        .into_iter()
        .filter_map(|hwnd| window_info(hwnd).map(|info| (hwnd, info)))
        .collect()
}

fn main() {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let move_notepad = std::env::args().any(|arg| arg == "--move-notepad");

    let monitors = monitors();
    println!("{} monitor(s)", monitors.len());
    for (index, area) in monitors.iter().enumerate() {
        println!(
            "  {index}: x={} y={} {}x{} scale={}",
            area.x, area.y, area.width, area.height, area.scale
        );
    }

    let list = windows();
    println!("{} visible window(s)", list.len());
    for (hwnd, info) in &list {
        let f = info.frame;
        println!(
            "  {hwnd:#x} x={} y={} {}x{}{}{} on {},{} {}x{} | {}",
            f.x,
            f.y,
            f.w,
            f.h,
            if info.maximized { " maximized" } else { "" },
            if info.minimized { " minimized" } else { "" },
            info.area.x,
            info.area.y,
            info.area.width,
            info.area.height,
            info.title
        );
    }

    if !move_notepad {
        return;
    }
    let Some((hwnd, info)) = list
        .iter()
        .find(|(_, info)| info.title.contains("Notepad") || info.title.contains("Bloco de Notas"))
    else {
        println!("no Notepad window found");
        return;
    };
    let area = info.area.rect();
    let half = Rect {
        w: area.w / 2,
        ..area
    };
    println!("before: {:?}", info.frame);
    println!("move to left half {half:?}: {}", place_window(*hwnd, half));
    println!("after:  {:?}", window_info(*hwnd).map(|info| info.frame));
    std::thread::sleep(std::time::Duration::from_secs(2));
    println!("move back: {}", place_window(*hwnd, info.frame));
    println!("after:  {:?}", window_info(*hwnd).map(|info| info.frame));
}
