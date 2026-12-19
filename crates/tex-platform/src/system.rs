use std::mem::size_of;
use std::ptr;

use windows_sys::Win32::Foundation::{HANDLE, HWND, LUID};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows_sys::Win32::System::Power::{IsPwrHibernateAllowed, SetSuspendState};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, RRF_RT_REG_DWORD, RegCloseKey, RegGetValueW,
    RegOpenKeyExW, RegSetValueExW,
};
use windows_sys::Win32::System::Shutdown::{
    EWX_LOGOFF, EWX_POWEROFF, EWX_REBOOT, EWX_SHUTDOWN, ExitWindowsEx, SHTDN_REASON_FLAG_PLANNED,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::Shell::{
    SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW, SHQUERYRBINFO,
    SHQueryRecycleBinW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, PostMessageW, SC_MONITORPOWER, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
    WM_SETTINGCHANGE, WM_SYSCOMMAND,
};

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const SE_SHUTDOWN_NAME: &str = "SeShutdownPrivilege";
const MONITOR_OFF: isize = 2;
const BROADCAST_WAIT_MS: u32 = 200;

/// What `run_system` can do. Opening the recycle bin is `open_path("shell:RecycleBinFolder")`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemAction {
    Lock,
    Sleep,
    Hibernate,
    ScreenOff,
    SignOut,
    Restart,
    ShutDown,
    EmptyBin,
    ToggleDark,
}

/// How many items the recycle bin holds and how many bytes they take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BinInfo {
    pub items: u64,
    pub bytes: u64,
}

/// Runs `action`. `false` when Windows refused it. The exit calls never force applications to
/// close, so the ones with unsaved work can still ask.
pub fn run_system(action: SystemAction) -> bool {
    match action {
        SystemAction::Lock => unsafe {
            windows_sys::Win32::System::Shutdown::LockWorkStation() != 0
        },
        SystemAction::Sleep => unsafe { SetSuspendState(0, 0, 0) != 0 },
        SystemAction::Hibernate => unsafe { SetSuspendState(1, 0, 0) != 0 },
        SystemAction::ScreenOff => unsafe {
            PostMessageW(
                HWND_BROADCAST,
                WM_SYSCOMMAND,
                SC_MONITORPOWER as usize,
                MONITOR_OFF,
            ) != 0
        },
        SystemAction::SignOut => exit_windows(EWX_LOGOFF),
        SystemAction::Restart => exit_windows(EWX_REBOOT),
        SystemAction::ShutDown => exit_windows(EWX_SHUTDOWN | EWX_POWEROFF),
        SystemAction::EmptyBin => unsafe {
            SHEmptyRecycleBinW(
                ptr::null_mut(),
                ptr::null(),
                SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
            ) >= 0
        },
        SystemAction::ToggleDark => toggle_dark(),
    }
}

/// Whether this machine can hibernate.
pub fn hibernate_allowed() -> bool {
    unsafe { IsPwrHibernateAllowed() != 0 }
}

/// The items and size of the recycle bin of every drive, or `None` when Windows cannot say.
pub fn recycle_bin() -> Option<BinInfo> {
    let mut info = SHQUERYRBINFO {
        cbSize: size_of::<SHQUERYRBINFO>() as u32,
        i64Size: 0,
        i64NumItems: 0,
    };
    let status = unsafe { SHQueryRecycleBinW(ptr::null(), &mut info) };
    (status >= 0).then(|| BinInfo {
        items: u64::try_from(info.i64NumItems).unwrap_or(0),
        bytes: u64::try_from(info.i64Size).unwrap_or(0),
    })
}

fn exit_windows(kind: u32) -> bool {
    enable_shutdown_privilege();
    unsafe { ExitWindowsEx(kind, SHTDN_REASON_FLAG_PLANNED) != 0 }
}

fn enable_shutdown_privilege() {
    let mut token: HANDLE = ptr::null_mut();
    let opened = unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
    };
    if opened == 0 {
        return;
    }
    let name = wide(SE_SHUTDOWN_NAME);
    let mut luid = LUID {
        LowPart: 0,
        HighPart: 0,
    };
    if unsafe { LookupPrivilegeValueW(ptr::null(), name.as_ptr(), &mut luid) } != 0 {
        let privileges = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        unsafe {
            AdjustTokenPrivileges(token, 0, &privileges, 0, ptr::null_mut(), ptr::null_mut())
        };
    }
    unsafe { windows_sys::Win32::Foundation::CloseHandle(token) };
}

/// Flips the apps and the system theme between light and dark, starting from the apps' value,
/// and tells the system so the open windows follow.
fn toggle_dark() -> bool {
    let Some(light) = read_flag("AppsUseLightTheme") else {
        return false;
    };
    let next = u32::from(light == 0);
    let wrote = write_flag("AppsUseLightTheme", next) & write_flag("SystemUsesLightTheme", next);
    if wrote {
        let area = wide("ImmersiveColorSet");
        let mut result = 0usize;
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST as HWND,
                WM_SETTINGCHANGE,
                0,
                area.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                BROADCAST_WAIT_MS,
                &mut result,
            )
        };
    }
    wrote
}

fn read_flag(name: &str) -> Option<u32> {
    let key = wide(PERSONALIZE);
    let value = wide(name);
    let mut data = 0u32;
    let mut size = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    (status == 0).then_some(data)
}

fn write_flag(name: &str, data: u32) -> bool {
    let key = wide(PERSONALIZE);
    let value = wide(name);
    let mut handle: HKEY = ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut handle,
        )
    };
    if status != 0 {
        return false;
    }
    let status = unsafe {
        RegSetValueExW(
            handle,
            value.as_ptr(),
            0,
            REG_DWORD,
            (&data as *const u32).cast(),
            size_of::<u32>() as u32,
        )
    };
    unsafe { RegCloseKey(handle) };
    status == 0
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
