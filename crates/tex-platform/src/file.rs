use std::ffi::OsString;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr;
use std::thread;

use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Ole::OleInitialize;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
    OPENFILENAMEW,
};
use windows_sys::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath};
use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

const PATH_CAPACITY: usize = 4096;

/// Shows an Open dialog for `.exe` files on its own thread, owned by the window in the
/// foreground, and calls `on_done` there with the chosen path (`None` when cancelled).
pub fn pick_file(
    title: &str,
    filter_name: &str,
    on_done: impl FnOnce(Option<String>) + Send + 'static,
) {
    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let filter: Vec<u16> = filter_name
        .encode_utf16()
        .chain(Some(0))
        .chain("*.exe".encode_utf16())
        .chain([0, 0])
        .collect();
    let owner = unsafe { GetForegroundWindow() } as usize;
    thread::spawn(move || {
        unsafe { OleInitialize(ptr::null()) };
        let mut path = vec![0u16; PATH_CAPACITY];
        let mut info: OPENFILENAMEW = unsafe { zeroed() };
        info.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        info.hwndOwner = owner as _;
        info.lpstrFilter = filter.as_ptr();
        info.nFilterIndex = 1;
        info.lpstrFile = path.as_mut_ptr();
        info.nMaxFile = path.len() as u32;
        info.lpstrTitle = title.as_ptr();
        info.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;
        if unsafe { GetOpenFileNameW(&mut info) } == 0 {
            on_done(None);
            return;
        }
        let length = path.iter().position(|&c| c == 0).unwrap_or(path.len());
        on_done(Some(String::from_utf16_lossy(&path[..length])));
    });
}

/// Shows a Save dialog for a PNG on its own thread, owned by `owner`, starting in the Pictures
/// folder with `file_name` suggested, and calls `on_done` there with the chosen path (`None`
/// when cancelled).
pub fn pick_save(
    title: &str,
    filter_name: &str,
    file_name: &str,
    owner: isize,
    on_done: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let filter: Vec<u16> = filter_name
        .encode_utf16()
        .chain(Some(0))
        .chain("*.png".encode_utf16())
        .chain([0, 0])
        .collect();
    let default_extension: Vec<u16> = "png".encode_utf16().chain(Some(0)).collect();
    let mut name: Vec<u16> = file_name.encode_utf16().take(PATH_CAPACITY - 1).collect();
    name.resize(PATH_CAPACITY, 0);
    let initial_folder = pictures_folder();
    thread::spawn(move || {
        unsafe { OleInitialize(ptr::null()) };
        let mut info: OPENFILENAMEW = unsafe { zeroed() };
        info.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        info.hwndOwner = owner as _;
        info.lpstrFilter = filter.as_ptr();
        info.nFilterIndex = 1;
        info.lpstrFile = name.as_mut_ptr();
        info.nMaxFile = name.len() as u32;
        info.lpstrInitialDir = initial_folder
            .as_ref()
            .map_or(ptr::null(), |folder| folder.as_ptr());
        info.lpstrTitle = title.as_ptr();
        info.Flags = OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR;
        info.lpstrDefExt = default_extension.as_ptr();
        if unsafe { GetSaveFileNameW(&mut info) } == 0 {
            on_done(None);
            return;
        }
        let length = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        let typed = PathBuf::from(OsString::from_wide(&name[..length]));
        on_done(Some(with_default_png(typed)));
    });
}

/// Adds `.png` to a path that has no extension, so a name typed without one is saved as PNG. A
/// typed extension is kept, and a dot in a folder name does not count as one.
fn with_default_png(path: PathBuf) -> PathBuf {
    if path.extension().is_some() {
        path
    } else {
        let mut named = path.into_os_string();
        named.push(".png");
        PathBuf::from(named)
    }
}

/// The Pictures known folder as a null-terminated path, `None` when Windows does not report it.
fn pictures_folder() -> Option<Vec<u16>> {
    let mut path: *mut u16 = ptr::null_mut();
    let result = unsafe { SHGetKnownFolderPath(&FOLDERID_Pictures, 0, ptr::null_mut(), &mut path) };
    if path.is_null() {
        return None;
    }
    let found = if result == 0 {
        let mut length = 0;
        while unsafe { *path.add(length) } != 0 {
            length += 1;
        }
        let mut wide = unsafe { std::slice::from_raw_parts(path, length) }.to_vec();
        wide.push(0);
        Some(wide)
    } else {
        None
    };
    unsafe { CoTaskMemFree(path as _) };
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_name_without_an_extension_gets_png() {
        assert_eq!(
            with_default_png(PathBuf::from(r"C:\Fotos\print")).as_path(),
            Path::new(r"C:\Fotos\print.png")
        );
    }

    #[test]
    fn a_dot_in_a_folder_name_is_not_an_extension() {
        assert_eq!(
            with_default_png(PathBuf::from(r"C:\v1.2\print")).as_path(),
            Path::new(r"C:\v1.2\print.png")
        );
    }

    #[test]
    fn a_typed_extension_is_kept() {
        assert_eq!(
            with_default_png(PathBuf::from(r"C:\Fotos\print.png")).as_path(),
            Path::new(r"C:\Fotos\print.png")
        );
        assert_eq!(
            with_default_png(PathBuf::from(r"C:\Fotos\print.jpg")).as_path(),
            Path::new(r"C:\Fotos\print.jpg")
        );
    }
}
