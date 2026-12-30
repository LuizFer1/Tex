use std::io;
use std::mem::{size_of, zeroed};
use std::ptr;
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_TRANSITIONS_FORCEDISABLED, DwmFlush, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW, HDC,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use crate::{Rect, WorkArea};

const HEADER_LEN: usize = size_of::<BITMAPINFOHEADER>();

const COMPOSITOR_FRAMES: u32 = 2;
const COMPOSITOR_MARGIN: Duration = Duration::from_millis(50);

/// Turns the fade Windows gives a window that shows or hides off or on again.
pub fn set_transitions(window: isize, on: bool) {
    let disabled = i32::from(!on);
    unsafe {
        DwmSetWindowAttribute(
            window as HWND,
            DWMWA_TRANSITIONS_FORCEDISABLED as u32,
            (&disabled as *const i32).cast(),
            size_of::<i32>() as u32,
        );
    }
}

/// Blocks until the compositor has drawn the screen without a window hidden just before.
pub fn wait_for_compositor() {
    for _ in 0..COMPOSITOR_FRAMES {
        unsafe { DwmFlush() };
    }
    thread::sleep(COMPOSITOR_MARGIN);
}

/// Takes a picture of the whole monitor that `area` belongs to, taskbar included, as `CF_DIB`
/// bytes (24 bits, so no program reads a missing alpha channel as transparency).
pub fn capture_monitor(area: &WorkArea) -> io::Result<Vec<u8>> {
    capture(monitor_frame(area)?)
}

/// The same with every monitor in one picture, placed as in the Windows settings.
pub fn capture_all_monitors() -> io::Result<Vec<u8>> {
    let metric = |index| unsafe { GetSystemMetrics(index) };
    capture(Rect {
        x: metric(SM_XVIRTUALSCREEN),
        y: metric(SM_YVIRTUALSCREEN),
        w: metric(SM_CXVIRTUALSCREEN),
        h: metric(SM_CYVIRTUALSCREEN),
    })
}

fn capture(frame: Rect) -> io::Result<Vec<u8>> {
    let screen = unsafe { GetDC(ptr::null_mut()) };
    if screen.is_null() {
        return Err(io::Error::other("no screen to capture"));
    }
    let dib = copy_pixels(screen, frame);
    unsafe { ReleaseDC(ptr::null_mut(), screen) };
    dib
}

/// The whole monitor that `area` belongs to, taskbar included, in screen coordinates.
pub fn monitor_frame(area: &WorkArea) -> io::Result<Rect> {
    let middle = POINT {
        x: area.x + (area.width / 2) as i32,
        y: area.y + (area.height / 2) as i32,
    };
    let mut info: MONITORINFO = unsafe { zeroed() };
    info.cbSize = size_of::<MONITORINFO>() as u32;
    let monitor = unsafe { MonitorFromPoint(middle, MONITOR_DEFAULTTONEAREST) };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return Err(io::Error::other("the monitor is gone"));
    }
    let frame = info.rcMonitor;
    Ok(Rect {
        x: frame.left,
        y: frame.top,
        w: frame.right - frame.left,
        h: frame.bottom - frame.top,
    })
}

/// Copies a rectangle of `source` into a packed bottom-up DIB: the header, then the rows.
fn copy_pixels(source: HDC, frame: Rect) -> io::Result<Vec<u8>> {
    let failed = || io::Error::other("could not copy the screen");
    let (header, size) = dib_header(frame.w, frame.h).ok_or_else(failed)?;
    let mut info: BITMAPINFO = unsafe { zeroed() };
    info.bmiHeader = header;
    let mut pixels = vec![0u8; size];
    let copied = unsafe {
        let memory = CreateCompatibleDC(source);
        let bitmap = CreateCompatibleBitmap(source, frame.w, frame.h);
        let mut lines = 0;
        if !memory.is_null() && !bitmap.is_null() {
            let previous = SelectObject(memory, bitmap);
            let drawn = BitBlt(
                memory, 0, 0, frame.w, frame.h, source, frame.x, frame.y, SRCCOPY,
            );
            SelectObject(memory, previous);
            if drawn != 0 {
                lines = GetDIBits(
                    memory,
                    bitmap,
                    0,
                    frame.h as u32,
                    pixels.as_mut_ptr().cast(),
                    &mut info,
                    DIB_RGB_COLORS,
                );
            }
        }
        DeleteObject(bitmap);
        DeleteDC(memory);
        lines == frame.h
    };
    if !copied {
        return Err(failed());
    }
    let mut dib = Vec::with_capacity(HEADER_LEN + size);
    dib.extend_from_slice(unsafe {
        std::slice::from_raw_parts((&raw const header).cast::<u8>(), HEADER_LEN)
    });
    dib.extend_from_slice(&pixels);
    Ok(dib)
}

/// The header of a 24-bit image and the bytes its rows take, each padded to 4 bytes.
fn dib_header(width: i32, height: i32) -> Option<(BITMAPINFOHEADER, usize)> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let stride = (width as usize).checked_mul(3)?.next_multiple_of(4);
    let size = stride.checked_mul(height as usize)?;
    let mut header: BITMAPINFOHEADER = unsafe { zeroed() };
    header.biSize = HEADER_LEN as u32;
    header.biWidth = width;
    header.biHeight = height;
    header.biPlanes = 1;
    header.biBitCount = 24;
    header.biCompression = BI_RGB;
    header.biSizeImage = u32::try_from(size).ok()?;
    Some((header, size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::{CreateDIBSection, SetPixelV};

    #[test]
    fn rows_are_padded_to_four_bytes() {
        assert_eq!(dib_header(3, 2).unwrap().1, 24);
        assert_eq!(dib_header(4, 2).unwrap().1, 24);
        assert_eq!(dib_header(1920, 1080).unwrap().1, 1920 * 1080 * 3);
        assert!(dib_header(0, 10).is_none());
        assert!(dib_header(10, -1).is_none());
    }

    /// Copies from a bitmap in memory, never from the screen.
    #[test]
    fn copies_a_rectangle_bottom_up_in_blue_green_red() {
        let dib = unsafe {
            let source = CreateCompatibleDC(ptr::null_mut());
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader = dib_header(4, 3).unwrap().0;
            let mut bits = ptr::null_mut();
            let bitmap =
                CreateDIBSection(source, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
            assert!(!bitmap.is_null());
            let previous = SelectObject(source, bitmap);
            SetPixelV(source, 1, 1, 0x0000_00ff);
            SetPixelV(source, 2, 2, 0x00ff_0000);
            let frame = Rect {
                x: 1,
                y: 1,
                w: 2,
                h: 2,
            };
            let dib = copy_pixels(source, frame);
            SelectObject(source, previous);
            DeleteObject(bitmap);
            DeleteDC(source);
            dib.unwrap()
        };
        assert_eq!(dib.len(), HEADER_LEN + 16);
        assert_eq!(dib[..4], (HEADER_LEN as u32).to_le_bytes());
        let rows = &dib[HEADER_LEN..];
        assert_eq!(rows[..6], [0, 0, 0, 255, 0, 0]);
        assert_eq!(rows[8..14], [0, 0, 255, 0, 0, 0]);
    }
}
