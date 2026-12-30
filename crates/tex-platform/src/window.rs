use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr;

use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, TRUE};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromRect,
    MonitorFromWindow,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetClassNameW, GetWindowLongW, GetWindowPlacement, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, IsZoomed, SW_MAXIMIZE, SW_RESTORE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SetWindowPos, ShowWindow, WINDOWPLACEMENT, WS_EX_TRANSPARENT,
};

use crate::windows::monitor_work_area;
use crate::{Rect, WorkArea};

const DESKTOP_CLASSES: [&str; 2] = ["Progman", "WorkerW"];
const TASKBAR_CLASSES: [&str; 2] = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

#[derive(Debug, Clone, PartialEq)]
pub struct WindowInfo {
    pub title: String,
    pub frame: Rect,
    pub maximized: bool,
    pub minimized: bool,
    pub area: WorkArea,
}

/// Title, visible frame and monitor work area of a top-level window. `None` for an invalid or
/// hidden window, a window of this process, the desktop, the taskbar and untitled windows.
/// `frame` leaves out the invisible border Windows 10 adds around windows; a minimized window
/// has no visible frame, so its restored position is given instead.
pub fn window_info(window: isize) -> Option<WindowInfo> {
    let hwnd = window as HWND;
    if hwnd.is_null() || unsafe { IsWindow(hwnd) } == 0 || unsafe { IsWindowVisible(hwnd) } == 0 {
        return None;
    }
    if is_cloaked(hwnd)
        || class_name(hwnd).is_some_and(|class| {
            DESKTOP_CLASSES.contains(&&*class) || TASKBAR_CLASSES.contains(&&*class)
        })
    {
        return None;
    }
    let mut process = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut process) };
    if process == unsafe { GetCurrentProcessId() } {
        return None;
    }
    let title = title(hwnd)?;
    let minimized = unsafe { IsIconic(hwnd) } != 0;
    let frame = if minimized {
        restored_frame(hwnd)?
    } else {
        visible_frame(hwnd)?
    };
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    Some(WindowInfo {
        title,
        frame,
        maximized: unsafe { IsZoomed(hwnd) } != 0,
        minimized,
        area: monitor_work_area(monitor)?,
    })
}

/// Visible frames of the windows on screen, top to bottom, for the snip tool's window choice. The
/// taskbar and Tex's own windows count; the desktop, cloaked, minimized, empty and click-through
/// windows do not.
pub fn visible_windows() -> Vec<Rect> {
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        if let Some(frame) = snip_frame(window) {
            unsafe { &mut *(list as *mut Vec<Rect>) }.push(frame);
        }
        TRUE
    }
    let mut list: Vec<Rect> = Vec::new();
    unsafe { EnumWindows(Some(collect), &mut list as *mut Vec<Rect> as LPARAM) };
    list
}

fn snip_frame(hwnd: HWND) -> Option<Rect> {
    if unsafe { IsWindowVisible(hwnd) } == 0
        || unsafe { IsIconic(hwnd) } != 0
        || is_cloaked(hwnd)
        || class_name(hwnd).is_some_and(|class| DESKTOP_CLASSES.contains(&&*class))
        || unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TRANSPARENT != 0
    {
        return None;
    }
    let frame = visible_frame(hwnd)?;
    (frame.w > 0 && frame.h > 0).then_some(frame)
}

/// Work areas of every monitor.
pub fn monitors() -> Vec<WorkArea> {
    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        list: LPARAM,
    ) -> BOOL {
        if let Some(area) = monitor_work_area(monitor) {
            unsafe { &mut *(list as *mut Vec<WorkArea>) }.push(area);
        }
        TRUE
    }
    let mut list = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            ptr::null_mut(),
            ptr::null(),
            Some(collect),
            &mut list as *mut Vec<WorkArea> as LPARAM,
        )
    };
    list
}

/// Puts the visible frame of the window exactly on `frame`, restoring it first when it is
/// maximized or minimized. Moving to a monitor with another DPI makes Windows resize the window
/// by itself, so it is moved first and sized afterwards, with the invisible border read again.
/// `false` when the window is gone or Windows refuses (an elevated window, for one).
pub fn place_window(window: isize, frame: Rect) -> bool {
    let hwnd = window as HWND;
    if hwnd.is_null() || unsafe { IsWindow(hwnd) } == 0 {
        return false;
    }
    if unsafe { IsZoomed(hwnd) != 0 || IsIconic(hwnd) != 0 } {
        unsafe { ShowWindow(hwnd, SW_RESTORE) };
    }
    let wanted = to_rect(frame);
    let destination = unsafe { MonitorFromRect(&wanted, MONITOR_DEFAULTTONEAREST) };
    if destination != unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) } {
        let Some(margins) = margins(hwnd) else {
            return false;
        };
        let moved = unsafe {
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                frame.x - margins.left,
                frame.y - margins.top,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        if moved == 0 {
            return false;
        }
    }
    for _ in 0..2 {
        let Some(margins) = margins(hwnd) else {
            return false;
        };
        let placed = unsafe {
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                frame.x - margins.left,
                frame.y - margins.top,
                frame.w + margins.left + margins.right,
                frame.h + margins.top + margins.bottom,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        if placed == 0 {
            return false;
        }
        if visible_frame(hwnd) == Some(frame) {
            break;
        }
    }
    true
}

/// `false` when the window is gone or Windows refuses.
pub fn maximize_window(window: isize) -> bool {
    let hwnd = window as HWND;
    if hwnd.is_null() || unsafe { IsWindow(hwnd) } == 0 {
        return false;
    }
    unsafe { ShowWindow(hwnd, SW_MAXIMIZE) };
    unsafe { IsZoomed(hwnd) != 0 }
}

/// `false` when the window is gone or Windows refuses.
pub fn restore_window(window: isize) -> bool {
    let hwnd = window as HWND;
    if hwnd.is_null() || unsafe { IsWindow(hwnd) } == 0 {
        return false;
    }
    unsafe { ShowWindow(hwnd, SW_RESTORE) };
    unsafe { IsZoomed(hwnd) == 0 && IsIconic(hwnd) == 0 }
}

struct Margins {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// How far the window's real rectangle reaches past its visible frame on each side.
fn margins(hwnd: HWND) -> Option<Margins> {
    let mut outer: RECT = unsafe { zeroed() };
    if unsafe { GetWindowRect(hwnd, &mut outer) } == 0 {
        return None;
    }
    let inner = dwm_frame(hwnd).unwrap_or(outer);
    Some(Margins {
        left: inner.left - outer.left,
        top: inner.top - outer.top,
        right: outer.right - inner.right,
        bottom: outer.bottom - inner.bottom,
    })
}

fn dwm_frame(hwnd: HWND) -> Option<RECT> {
    let mut rect: RECT = unsafe { zeroed() };
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut rect as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        )
    };
    (result == 0).then_some(rect)
}

fn visible_frame(hwnd: HWND) -> Option<Rect> {
    if let Some(rect) = dwm_frame(hwnd) {
        return Some(from_rect(rect));
    }
    let mut rect: RECT = unsafe { zeroed() };
    (unsafe { GetWindowRect(hwnd, &mut rect) } != 0).then(|| from_rect(rect))
}

fn restored_frame(hwnd: HWND) -> Option<Rect> {
    let mut placement: WINDOWPLACEMENT = unsafe { zeroed() };
    placement.length = size_of::<WINDOWPLACEMENT>() as u32;
    (unsafe { GetWindowPlacement(hwnd, &mut placement) } != 0)
        .then(|| from_rect(placement.rcNormalPosition))
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        )
    };
    result == 0 && cloaked != 0
}

fn class_name(hwnd: HWND) -> Option<String> {
    let mut buffer = [0u16; 256];
    let length = unsafe { GetClassNameW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    (length > 0).then(|| String::from_utf16_lossy(&buffer[..length as usize]))
}

fn title(hwnd: HWND) -> Option<String> {
    let length = unsafe { GetWindowTextLengthW(hwnd) };
    if length <= 0 {
        return None;
    }
    let mut buffer = vec![0u16; length as usize + 1];
    let copied = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    if copied <= 0 {
        return None;
    }
    let title = String::from_utf16_lossy(&buffer[..copied as usize]);
    (!title.trim().is_empty()).then_some(title)
}

fn to_rect(frame: Rect) -> RECT {
    RECT {
        left: frame.x,
        top: frame.y,
        right: frame.x + frame.w,
        bottom: frame.y + frame.h,
    }
}

fn from_rect(rect: RECT) -> Rect {
    Rect {
        x: rect.left,
        y: rect.top,
        w: rect.right - rect.left,
        h: rect.bottom - rect.top,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_windows_lists_only_frames_with_size() {
        assert!(
            visible_windows()
                .iter()
                .all(|frame| frame.w > 0 && frame.h > 0)
        );
    }
}
