use std::cell::RefCell;
use std::io;
use std::mem::{size_of, zeroed};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, SendInput, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
    VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::Input::{RAWINPUTDEVICE, RIDEV_REMOVE, RegisterRawInputDevices};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CallWindowProcW, DispatchMessageW, GWLP_WNDPROC, GetMessageW, HC_ACTION,
    KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, PostThreadMessageW, SetWindowLongPtrW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WNDPROC,
};

static TRACKER: Mutex<Tracker> = Mutex::new(Tracker::new(false, false));
type Callback = Box<dyn Fn() + Send>;
static ACTIONS: Mutex<Option<KeyActions>> = Mutex::new(None);
static COUNT_INJECTED: AtomicBool = AtomicBool::new(false);

/// What the keyboard hook calls. The callbacks run on the hook thread, so they must return at once.
pub struct KeyActions {
    /// The Windows key pressed and released on its own, or `None` to leave that key to Windows.
    pub on_win: Option<Callback>,
    /// Win+Shift+S, which is swallowed, or `None` to leave that combination to Windows.
    pub on_snip: Option<Callback>,
}

/// Calls the Windows key action when it is pressed and released on its own, instead of opening
/// the Start menu, and the snip action on Win+Shift+S. Win+other keys keep working. One hook per
/// process; dropping it removes the hook.
///
/// The hook keeps the Windows key from Windows until another key shows it is a combination, and
/// then sends the key-down before that key. Windows does not call the hook while a window of this
/// process has the focus; [`catch_windows_key`] covers that window for the Windows key, and
/// [`stop_raw_keyboard`] lets the hook see the keys while those windows have the focus.
pub struct WinKeyHook {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl WinKeyHook {
    pub fn start(actions: KeyActions) -> io::Result<WinKeyHook> {
        let lone = actions.on_win.is_some();
        let snip = actions.on_snip.is_some();
        *lock(&TRACKER) = Tracker::new(lone, snip);
        COUNT_INJECTED.store(
            cfg!(debug_assertions) && std::env::var_os("TEX_HOOK_INJECTED").is_some(),
            Ordering::Relaxed,
        );
        *lock(&ACTIONS) = Some(actions);
        let (ready, started) = mpsc::channel();
        let thread = thread::spawn(move || {
            let hook = unsafe {
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), GetModuleHandleW(ptr::null()), 0)
            };
            if hook.is_null() {
                let _ = ready.send(Err(io::Error::last_os_error()));
                return;
            }
            let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
            let mut message: MSG = unsafe { zeroed() };
            while unsafe { GetMessageW(&mut message, ptr::null_mut(), 0, 0) } > 0 {
                unsafe {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            unsafe { UnhookWindowsHookEx(hook) };
        });
        match started.recv() {
            Ok(Ok(thread_id)) => Ok(WinKeyHook {
                thread_id,
                thread: Some(thread),
            }),
            Ok(Err(error)) => {
                let _ = thread.join();
                reset_hook();
                Err(error)
            }
            Err(_) => {
                reset_hook();
                Err(io::Error::other("keyboard hook thread stopped"))
            }
        }
    }
}

impl Drop for WinKeyHook {
    fn drop(&mut self) {
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        reset_hook();
    }
}

/// Removes this process's raw keyboard registration. winit registers raw keyboard input, and
/// Windows does not call this process's low-level keyboard hook while one of its windows has the
/// focus if that input is registered.
pub fn stop_raw_keyboard() {
    let device = RAWINPUTDEVICE {
        usUsagePage: 0x01,
        usUsage: 0x06,
        dwFlags: RIDEV_REMOVE,
        hwndTarget: ptr::null_mut(),
    };
    unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) };
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn reset_hook() {
    *lock(&ACTIONS) = None;
    *lock(&TRACKER) = Tracker::new(false, false);
}

struct CaughtWindow {
    window: isize,
    previous: WNDPROC,
    tracker: Tracker,
    on_press: std::rc::Rc<dyn Fn() -> bool>,
}

thread_local! {
    static CAUGHT: RefCell<Vec<CaughtWindow>> = const { RefCell::new(Vec::new()) };
}

/// The low-level hook is not called while a window of this process has the focus, so `window`
/// gets the Windows key itself. Windows decides to open the Start menu on the release of a lone
/// Windows key before the window sees it, so this sends the mask key on the key-down, which
/// makes the press a combination to Windows, and calls `on_press` on the lone release, swallowing
/// it when `on_press` returns true. Call it on the window's own thread, once per window.
pub fn catch_windows_key(window: isize, on_press: impl Fn() -> bool + 'static) {
    if CAUGHT.with_borrow(|caught| caught.iter().any(|entry| entry.window == window)) {
        return;
    }
    let previous = unsafe {
        SetWindowLongPtrW(
            window as HWND,
            GWLP_WNDPROC,
            caught_window_proc as *const () as isize,
        )
    };
    if previous == 0 {
        return;
    }
    CAUGHT.with_borrow_mut(|caught| {
        caught.push(CaughtWindow {
            window,
            previous: unsafe { std::mem::transmute::<isize, WNDPROC>(previous) },
            tracker: Tracker::new(true, false),
            on_press: std::rc::Rc::new(on_press),
        });
    });
}

unsafe extern "system" fn caught_window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
    let up = matches!(message, WM_KEYUP | WM_SYSKEYUP);
    let key = wparam as u16;
    let found = CAUGHT.with_borrow_mut(|caught| {
        let entry = caught
            .iter_mut()
            .find(|entry| entry.window == window as isize)?;
        let action = if (down || up) && key != MASK_KEY {
            entry.tracker.key(key, down)
        } else {
            Action::Pass
        };
        Some((entry.previous, action, std::rc::Rc::clone(&entry.on_press)))
    });
    let Some((previous, action, on_press)) = found else {
        return 0;
    };
    if action == Action::Swallow && lparam & (1 << 30) == 0 {
        tap_key(MASK_KEY);
    }
    if action == Action::Pressed && on_press() {
        return 0;
    }
    unsafe { CallWindowProcW(previous, window, message, wparam, lparam) }
}

/// Calls one of the hook's actions, chosen by `pick`, on the hook thread.
fn fire(pick: fn(&KeyActions) -> &Option<Callback>) {
    let actions = lock(&ACTIONS);
    if let Some(callback) = actions.as_ref().and_then(|actions| pick(actions).as_ref()) {
        callback();
    }
}

/// Injected keys pass without the tracker: Tex's own always, others unless a debug build was
/// started with `TEX_HOOK_INJECTED`.
fn passes_untracked(event: &KBDLLHOOKSTRUCT) -> bool {
    if event.flags & LLKHF_INJECTED == 0 {
        return false;
    }
    if event.dwExtraInfo == OWN_INPUT {
        return true;
    }
    !(cfg!(debug_assertions) && COUNT_INJECTED.load(Ordering::Relaxed))
}

/// Reads the keys a snip relies on before the tracker takes an S key-down, so a key-up lost to the
/// secure desktop or Win+L does not leave S swallowed.
fn check_held_keys(key: u16, down: bool) {
    if down && key == KEY_S && lock(&TRACKER).would_snip() {
        let shift = physically_down(VK_SHIFT);
        let windows = physically_down(VK_LWIN) || physically_down(VK_RWIN);
        lock(&TRACKER).confirm_snip(shift, windows);
    }
}

fn physically_down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key as i32) < 0 }
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let message = wparam as u32;
        let down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
        let key = event.vkCode as u16;
        let action = if passes_untracked(event) {
            Action::Pass
        } else {
            check_held_keys(key, down);
            lock(&TRACKER).key(key, down)
        };
        match action {
            Action::Pass => {}
            Action::Swallow => return 1,
            Action::SendWinFirst(win) => send_key_down(win),
            Action::Pressed => {
                fire(|actions| &actions.on_win);
                return 1;
            }
            Action::Snip { mask } => {
                if mask {
                    tap_key(MASK_KEY);
                }
                fire(|actions| &actions.on_snip);
                return 1;
            }
        }
    }
    unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Pass,
    Swallow,
    /// Another key while the Windows key is held: send the Windows key-down before it.
    SendWinFirst(u16),
    /// The Windows key was released on its own: swallow it and call back.
    Pressed,
    /// Win+Shift+S. `mask` when Windows already has the Windows key-down.
    Snip {
        mask: bool,
    },
}

/// Where the Windows key stands with respect to Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold {
    /// Held back from Windows: a release on its own calls back.
    Held,
    /// Windows has the key-down, so the key behaves as usual.
    Given,
    /// A snip took the combination before Windows got the key, so its release is swallowed.
    Spent,
}

/// Bits of `Tracker::keys`: one per physical Shift, Ctrl and Alt key, generic codes included.
const SHIFT_BITS: u16 = 0x007;
const CTRL_BITS: u16 = 0x038;
const ALT_BITS: u16 = 0x1C0;

/// The bit of a modifier key in `Tracker::keys`, 0 for any other key.
fn modifier_bit(key: u16) -> u16 {
    match key {
        VK_SHIFT => 1 << 0,
        VK_LSHIFT => 1 << 1,
        VK_RSHIFT => 1 << 2,
        VK_CONTROL => 1 << 3,
        VK_LCONTROL => 1 << 4,
        VK_RCONTROL => 1 << 5,
        VK_MENU => 1 << 6,
        VK_LMENU => 1 << 7,
        VK_RMENU => 1 << 8,
        _ => 0,
    }
}

#[derive(Debug)]
struct Tracker {
    lone: bool,
    snip: bool,
    keys: u16,
    win: Option<u16>,
    hold: Hold,
    /// The S of a snip, from its key-down to its key-up.
    snip_key: bool,
}

impl Tracker {
    const fn new(lone: bool, snip: bool) -> Tracker {
        Tracker {
            lone,
            snip,
            keys: 0,
            win: None,
            hold: Hold::Given,
            snip_key: false,
        }
    }

    /// Whether an S key-down now would be a snip, without changing anything.
    fn would_snip(&self) -> bool {
        self.snip
            && !self.snip_key
            && self.win.is_some()
            && self.keys & SHIFT_BITS != 0
            && self.keys & (CTRL_BITS | ALT_BITS) == 0
    }

    /// Lets go of the Shift and Windows keys that are up, before a snip is taken. Shift is never
    /// swallowed, so the system reports it. The Windows key is read only while Windows has it:
    /// a key the hook swallowed is not in the system's key state.
    fn confirm_snip(&mut self, shift_down: bool, windows_down: bool) {
        if !shift_down {
            self.keys &= !SHIFT_BITS;
        }
        if self.hold == Hold::Given && !windows_down {
            self.win = None;
        }
    }

    fn key(&mut self, key: u16, down: bool) -> Action {
        let bit = modifier_bit(key);
        if down {
            self.keys |= bit;
        } else {
            self.keys &= !bit;
        }
        if key == VK_LWIN || key == VK_RWIN {
            return self.windows_key(key, down);
        }
        if key == KEY_S && self.snip_key {
            if !down {
                self.snip_key = false;
            }
            return Action::Swallow;
        }
        if !down {
            return Action::Pass;
        }
        if key == KEY_S && self.would_snip() {
            let mask = self.hold == Hold::Given;
            if self.hold == Hold::Held {
                self.hold = Hold::Spent;
            }
            self.snip_key = true;
            return Action::Snip { mask };
        }
        match (self.win, self.hold) {
            (Some(win), Hold::Held | Hold::Spent) => {
                self.hold = Hold::Given;
                Action::SendWinFirst(win)
            }
            _ => Action::Pass,
        }
    }

    fn windows_key(&mut self, key: u16, down: bool) -> Action {
        if !down {
            if self.win != Some(key) {
                return Action::Pass;
            }
            self.win = None;
            return match self.hold {
                Hold::Held => Action::Pressed,
                Hold::Spent => Action::Swallow,
                Hold::Given => Action::Pass,
            };
        }
        match self.win {
            None => {
                self.win = Some(key);
                if self.lone {
                    self.hold = Hold::Held;
                    Action::Swallow
                } else {
                    self.hold = Hold::Given;
                    Action::Pass
                }
            }
            Some(_) if self.hold != Hold::Given => Action::Swallow,
            Some(_) => Action::Pass,
        }
    }
}

/// Sent from inside the hook, the key-down is processed before the key being hooked.
fn send_key_down(key: u16) {
    let input = key_input(key, KEYEVENTF_EXTENDEDKEY);
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
}

/// A key Windows assigns nothing to, so pressing it has no effect anywhere, while it still
/// counts as a key: pressed while the Windows key is down, it keeps the Start menu from opening
/// on the release, and sent by this process, it lets the process take the foreground.
pub(crate) const MASK_KEY: u16 = 0xE8;

/// `dwExtraInfo` of every key this process sends, so the hook passes them without tracking.
pub(crate) const OWN_INPUT: usize = 0x0054_4558;

const KEY_S: u16 = 0x53;

/// Both events are injected, so the hook passes them on.
pub(crate) fn tap_key(key: u16) {
    let inputs = [key_input(key, 0), key_input(key, KEYEVENTF_KEYUP)];
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
}

fn key_input(key: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OWN_INPUT,
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: u16 = 0x45;
    const S: u16 = 0x53;
    const SHIFT: u16 = 0xA0;
    const RSHIFT: u16 = 0xA1;
    const CTRL: u16 = 0xA2;
    const ALT: u16 = 0xA4;

    #[test]
    fn a_lone_press_never_reaches_windows() {
        let mut tracker = Tracker::new(true, false);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pressed);
        assert_eq!(tracker.key(E, true), Action::Pass);
    }

    #[test]
    fn a_combination_gets_the_windows_key_first() {
        let mut tracker = Tracker::new(true, false);
        assert_eq!(tracker.key(VK_RWIN, true), Action::Swallow);
        assert_eq!(tracker.key(SHIFT, true), Action::SendWinFirst(VK_RWIN));
        assert_eq!(tracker.key(E, true), Action::Pass);
        assert_eq!(tracker.key(VK_RWIN, true), Action::Pass);
        assert_eq!(tracker.key(E, false), Action::Pass);
        assert_eq!(tracker.key(VK_RWIN, false), Action::Pass);
        assert_eq!(tracker.key(VK_RWIN, true), Action::Swallow);
        assert_eq!(tracker.key(VK_RWIN, false), Action::Pressed);
    }

    #[test]
    fn key_ups_it_did_not_hold_go_through() {
        let mut tracker = Tracker::new(true, false);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pass);
        assert_eq!(tracker.key(E, false), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(VK_RWIN, true), Action::Swallow);
        assert_eq!(tracker.key(VK_RWIN, false), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pressed);
    }

    #[test]
    fn without_the_snip_option_win_s_goes_to_windows() {
        let mut tracker = Tracker::new(true, false);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(SHIFT, true), Action::SendWinFirst(VK_LWIN));
        assert_eq!(tracker.key(S, true), Action::Pass);
        assert_eq!(tracker.key(S, false), Action::Pass);
    }

    #[test]
    fn the_chord_works_in_any_order() {
        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(SHIFT, true), Action::SendWinFirst(VK_LWIN));
        assert_eq!(tracker.key(S, true), Action::Snip { mask: true });
        assert_eq!(tracker.key(S, false), Action::Swallow);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pass);

        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(SHIFT, true), Action::Pass);
        assert_eq!(tracker.key(VK_RWIN, true), Action::Swallow);
        assert_eq!(tracker.key(S, true), Action::Snip { mask: false });
        assert_eq!(tracker.key(S, false), Action::Swallow);
        assert_eq!(tracker.key(VK_RWIN, false), Action::Swallow);
        assert_eq!(tracker.key(VK_RWIN, true), Action::Swallow);
        assert_eq!(tracker.key(VK_RWIN, false), Action::Pressed);
    }

    #[test]
    fn the_chord_works_without_the_lone_key() {
        let mut tracker = Tracker::new(false, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Pass);
        assert_eq!(tracker.key(SHIFT, true), Action::Pass);
        assert_eq!(tracker.key(S, true), Action::Snip { mask: true });
        assert_eq!(tracker.key(S, false), Action::Swallow);
        assert_eq!(tracker.key(SHIFT, false), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pass);
    }

    #[test]
    fn without_the_lone_key_a_win_press_is_never_pressed() {
        let mut tracker = Tracker::new(false, false);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Pass);
        assert_eq!(tracker.key(E, true), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pass);
    }

    #[test]
    fn repeats_and_the_release_of_s_are_swallowed() {
        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(SHIFT, true), Action::SendWinFirst(VK_LWIN));
        assert_eq!(tracker.key(S, true), Action::Snip { mask: true });
        assert_eq!(tracker.key(S, true), Action::Swallow);
        assert_eq!(tracker.key(SHIFT, false), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pass);
        assert_eq!(tracker.key(S, true), Action::Swallow);
        assert_eq!(tracker.key(S, false), Action::Swallow);
        assert_eq!(tracker.key(S, true), Action::Pass);
        assert_eq!(tracker.key(E, true), Action::Pass);
        assert_eq!(tracker.key(E, false), Action::Pass);
    }

    #[test]
    fn releasing_win_before_s_opens_nothing() {
        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pressed);
        assert_eq!(tracker.key(SHIFT, true), Action::Pass);
        assert_eq!(tracker.key(S, true), Action::Pass);
        assert_eq!(tracker.key(S, false), Action::Pass);

        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(SHIFT, true), Action::SendWinFirst(VK_LWIN));
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pass);
        assert_eq!(tracker.key(S, true), Action::Pass);
        assert_eq!(tracker.key(S, false), Action::Pass);
    }

    #[test]
    fn other_chords_go_to_windows() {
        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(S, true), Action::SendWinFirst(VK_LWIN));
        assert_eq!(tracker.key(S, false), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pass);

        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(SHIFT, true), Action::SendWinFirst(VK_LWIN));
        assert_eq!(tracker.key(E, true), Action::Pass);
        assert_eq!(tracker.key(E, false), Action::Pass);
        assert_eq!(tracker.key(SHIFT, false), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pass);

        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(CTRL, true), Action::SendWinFirst(VK_LWIN));
        assert_eq!(tracker.key(SHIFT, true), Action::Pass);
        assert_eq!(tracker.key(S, true), Action::Pass);
        assert_eq!(tracker.key(S, false), Action::Pass);
        assert_eq!(tracker.key(SHIFT, false), Action::Pass);
        assert_eq!(tracker.key(CTRL, false), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pass);

        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(ALT, true), Action::SendWinFirst(VK_LWIN));
        assert_eq!(tracker.key(SHIFT, true), Action::Pass);
        assert_eq!(tracker.key(S, true), Action::Pass);
        assert_eq!(tracker.key(S, false), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pass);
    }

    #[test]
    fn a_second_chord_while_win_is_held_fires_again() {
        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(SHIFT, true), Action::SendWinFirst(VK_LWIN));
        assert_eq!(tracker.key(S, true), Action::Snip { mask: true });
        assert_eq!(tracker.key(S, false), Action::Swallow);
        assert_eq!(tracker.key(S, true), Action::Snip { mask: true });
        assert_eq!(tracker.key(S, false), Action::Swallow);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pass);

        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(SHIFT, true), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(S, true), Action::Snip { mask: false });
        assert_eq!(tracker.key(S, false), Action::Swallow);
        assert_eq!(tracker.key(S, true), Action::Snip { mask: false });
        assert_eq!(tracker.key(S, false), Action::Swallow);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Swallow);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pressed);
    }

    #[test]
    fn a_ctrl_or_alt_keeps_the_chord_out_until_it_is_released() {
        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(CTRL, true), Action::SendWinFirst(VK_LWIN));
        assert_eq!(tracker.key(SHIFT, true), Action::Pass);
        assert_eq!(tracker.key(S, true), Action::Pass);
        assert_eq!(tracker.key(S, false), Action::Pass);
        assert_eq!(tracker.key(CTRL, false), Action::Pass);
        assert_eq!(tracker.key(S, true), Action::Snip { mask: true });
        assert_eq!(tracker.key(S, false), Action::Swallow);
    }

    #[test]
    fn modifiers_are_tracked_one_physical_key_at_a_time() {
        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(RSHIFT, true), Action::Pass);
        assert_eq!(tracker.key(SHIFT, true), Action::Pass);
        assert_eq!(tracker.key(SHIFT, false), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(S, true), Action::Snip { mask: false });
        assert_eq!(tracker.key(S, false), Action::Swallow);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Swallow);

        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_SHIFT, true), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(S, true), Action::Snip { mask: false });
    }

    #[test]
    fn the_peek_matches_the_snip_and_changes_nothing() {
        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(SHIFT, true), Action::SendWinFirst(VK_LWIN));
        assert!(tracker.would_snip());
        assert!(tracker.would_snip());
        assert_eq!(tracker.key(S, true), Action::Snip { mask: true });
        assert!(!tracker.would_snip());
    }

    #[test]
    fn confirm_snip_lets_go_of_a_shift_the_system_does_not_hold() {
        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(SHIFT, true), Action::SendWinFirst(VK_LWIN));
        tracker.confirm_snip(false, true);
        assert!(!tracker.would_snip());
        assert_eq!(tracker.key(S, true), Action::Pass);
        assert_eq!(tracker.key(S, false), Action::Pass);
        assert_eq!(tracker.key(SHIFT, true), Action::Pass);
        assert_eq!(tracker.key(S, true), Action::Snip { mask: true });
        assert_eq!(tracker.key(S, false), Action::Swallow);
    }

    #[test]
    fn a_windows_key_the_hook_holds_is_not_read_from_the_system() {
        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        tracker.confirm_snip(true, false);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pressed);
    }

    #[test]
    fn shift_win_s_snips_when_the_swallowed_windows_key_reads_up() {
        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(SHIFT, true), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        tracker.confirm_snip(true, false);
        assert_eq!(tracker.key(S, true), Action::Snip { mask: false });
        assert_eq!(tracker.key(S, false), Action::Swallow);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Swallow);
    }

    #[test]
    fn a_second_s_snips_while_the_windows_key_is_spent() {
        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(SHIFT, true), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(S, true), Action::Snip { mask: false });
        assert_eq!(tracker.key(S, false), Action::Swallow);
        tracker.confirm_snip(true, false);
        assert_eq!(tracker.key(S, true), Action::Snip { mask: false });
        assert_eq!(tracker.key(S, false), Action::Swallow);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Swallow);
    }

    #[test]
    fn a_given_windows_key_that_is_up_lets_s_pass() {
        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        assert_eq!(tracker.key(SHIFT, true), Action::SendWinFirst(VK_LWIN));
        tracker.confirm_snip(true, false);
        assert_eq!(tracker.key(S, true), Action::Pass);
        assert_eq!(tracker.key(S, false), Action::Pass);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pass);
    }

    #[test]
    fn confirm_snip_with_the_keys_down_changes_nothing() {
        let mut tracker = Tracker::new(true, true);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Swallow);
        tracker.confirm_snip(true, true);
        assert_eq!(tracker.key(VK_LWIN, false), Action::Pressed);
    }

    #[test]
    fn the_snip_option_alone_leaves_the_lone_key_as_before() {
        let mut tracker = Tracker::new(false, false);
        assert_eq!(tracker.key(VK_LWIN, true), Action::Pass);
        assert!(!tracker.would_snip());
        assert_eq!(tracker.key(SHIFT, true), Action::Pass);
        assert_eq!(tracker.key(S, true), Action::Pass);
    }
}
