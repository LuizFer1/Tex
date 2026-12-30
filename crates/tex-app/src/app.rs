use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use global_hotkey::GlobalHotKeyManager;
use global_hotkey::hotkey::HotKey;
use slint::language::ColorScheme;
use tex_platform::{
    KeyActions, Rect, WinKeyHook, WindowInfo, system_uses_dark_theme, user_language,
};

use crate::clipboard_client::ClientSettings;
use crate::favorites::{self, Favorites, Shown};
use crate::search_client::SearchOptions;
use crate::settings::{self, Language, Search, Settings, Theme};
use crate::shortcut::Shortcut;
use crate::sys_cmd;
use crate::usage::{self, Usage};

/// Everything the UI thread changes at run time: the settings and what applies them.
pub struct AppState {
    pub settings: Settings,
    pub path: PathBuf,
    pub favorites: Favorites,
    pub usage: Usage,
    pub closed_at: Option<Instant>,
    pub hotkey_failed: bool,
    pub history_hotkey_failed: bool,
    pub winkey_error: String,
    pub capture_error: String,
    pub paste_target: isize,
    pub previous_foreground: isize,
    /// The window the popup's window commands act on, read when the popup opens.
    pub window_target: Option<(isize, WindowInfo)>,
    /// Where each window was before the last command, for "restore".
    pub window_before: HashMap<isize, Rect>,
    /// The system command whose row waits for a second Enter.
    pub sys_pending: Option<sys_cmd::Pending>,
    /// The recycle bin's size, read once per popup opening.
    pub bin: sys_cmd::BinCache,
    /// Whether the machine can hibernate, read when the popup opens.
    pub hibernate: bool,
    /// Set when a system command failed, so the popup comes back with the same query.
    pub reopen_keeps: bool,
    pub theme_preview: Option<Theme>,
    /// Whether Windows has its animations on, read each time a window opens.
    pub system_animations: bool,
    pub mask_mode: bool,
    pub mask_clips: Vec<String>,
    pub mask_chosen: usize,
    pub mask_rows: Vec<crate::mask_cmd::Row>,
    pub mask_copy: Option<String>,
    pub mask_seed: Option<String>,
    /// The work area the popup or the history last opened on, where the copy notice goes.
    pub hud_area: Option<tex_platform::WorkArea>,
    pub mask_seed_text: Option<String>,
    pub gen_cache: Option<(crate::gen_cmd::Key, Vec<String>)>,
    hotkeys: GlobalHotKeyManager,
    hotkey: Option<HotKey>,
    history_hotkey: Option<HotKey>,
    winkey: Option<WinKeyHook>,
}

const TRAY_CLICK_GRACE: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyError {
    Conflict,
    Register,
}

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

/// Clicking the tray icon takes the focus from the popup, which hides it just before the
/// click arrives, so a popup that closed this recently still counts as open.
pub fn tray_click_closes(closed_at: Option<Instant>, now: Instant) -> bool {
    closed_at.is_some_and(|closed_at| now.saturating_duration_since(closed_at) < TRAY_CLICK_GRACE)
}

pub fn init(state: AppState) {
    APP.with_borrow_mut(|app| *app = Some(state));
}

/// Runs `f` on the app state. Keep it short: never call into Slint callbacks from inside.
pub fn with_app<R>(f: impl FnOnce(&mut AppState) -> R) -> R {
    APP.with_borrow_mut(|app| f(app.as_mut().expect("app state initialized")))
}

impl AppState {
    pub fn new(
        settings: Settings,
        path: PathBuf,
        favorites: Favorites,
        usage: Usage,
        hotkeys: GlobalHotKeyManager,
    ) -> Self {
        Self {
            settings,
            path,
            favorites,
            usage,
            closed_at: None,
            hotkey_failed: false,
            history_hotkey_failed: false,
            winkey_error: String::new(),
            capture_error: String::new(),
            paste_target: 0,
            previous_foreground: 0,
            window_target: None,
            window_before: HashMap::new(),
            sys_pending: None,
            bin: sys_cmd::BinCache::default(),
            hibernate: false,
            reopen_keeps: false,
            theme_preview: None,
            system_animations: tex_platform::system_animations(),
            mask_mode: false,
            mask_clips: Vec::new(),
            mask_chosen: 0,
            mask_rows: Vec::new(),
            mask_copy: None,
            mask_seed: None,
            hud_area: None,
            mask_seed_text: None,
            gen_cache: None,
            hotkeys,
            hotkey: None,
            history_hotkey: None,
            winkey: None,
        }
    }

    pub fn save_favorites(&self) {
        let _ = settings::save_text(&favorites::favorites_path(), &self.favorites.to_toml());
    }

    pub fn save_usage(&self) {
        let _ = settings::save_text(&usage::usage_path(), &self.usage.to_toml());
    }

    /// The categories Settings › Search lets the popup show.
    pub fn shown(&self) -> Shown {
        let search = &self.settings.search;
        Shown {
            apps: search.show_apps,
            files: search.show_files,
            folders: search.show_folders,
        }
    }

    /// Forgets the command panel's texts and selection, when the popup closes or stops being a command.
    pub fn clear_mask(&mut self) {
        self.mask_mode = false;
        self.mask_clips = Vec::new();
        self.mask_chosen = 0;
        self.mask_rows = Vec::new();
        self.mask_copy = None;
        self.mask_seed_text = None;
        self.gen_cache = None;
    }

    pub fn shortcut(&self) -> Shortcut {
        Shortcut::parse(&self.settings.general.hotkey)
            .or_else(|| Shortcut::parse(settings::DEFAULT_HOTKEY))
            .expect("default hotkey parses")
    }

    /// Registers the saved shortcut again if it is not registered.
    pub fn resume_hotkey(&mut self) {
        if self.hotkey.is_some() {
            return;
        }
        let hotkey = self.shortcut().hotkey();
        self.hotkey_failed = self.hotkeys.register(hotkey).is_err();
        if !self.hotkey_failed {
            self.hotkey = Some(hotkey);
        }
    }

    pub fn suspend_hotkey(&mut self) {
        if let Some(hotkey) = self.hotkey.take() {
            let _ = self.hotkeys.unregister(hotkey);
        }
    }

    /// Swaps the global shortcut. On failure the previous one is registered again.
    pub fn apply_hotkey(&mut self, shortcut: &Shortcut) -> Result<(), HotkeyError> {
        self.suspend_hotkey();
        if shortcut.canonical() == self.history_shortcut().canonical() {
            self.resume_hotkey();
            return Err(HotkeyError::Conflict);
        }
        let hotkey = shortcut.hotkey();
        if self.hotkeys.register(hotkey).is_ok() {
            self.hotkey = Some(hotkey);
            self.hotkey_failed = false;
            self.settings.general.hotkey = shortcut.canonical();
            Ok(())
        } else {
            self.resume_hotkey();
            Err(HotkeyError::Register)
        }
    }

    pub fn history_shortcut(&self) -> Shortcut {
        Shortcut::parse(&self.settings.clipboard.hotkey)
            .or_else(|| Shortcut::parse(settings::DEFAULT_HISTORY_HOTKEY))
            .expect("default history hotkey parses")
    }

    /// Registers the saved clipboard history shortcut again if it is not registered.
    pub fn resume_history_hotkey(&mut self) {
        if self.history_hotkey.is_some() {
            return;
        }
        let hotkey = self.history_shortcut().hotkey();
        self.history_hotkey_failed = self.hotkeys.register(hotkey).is_err();
        if !self.history_hotkey_failed {
            self.history_hotkey = Some(hotkey);
        }
    }

    pub fn suspend_history_hotkey(&mut self) {
        if let Some(hotkey) = self.history_hotkey.take() {
            let _ = self.hotkeys.unregister(hotkey);
        }
    }

    /// Swaps the clipboard history shortcut. On failure the previous one is registered again.
    pub fn apply_history_hotkey(&mut self, shortcut: &Shortcut) -> Result<(), HotkeyError> {
        self.suspend_history_hotkey();
        if shortcut.canonical() == self.shortcut().canonical() {
            self.resume_history_hotkey();
            return Err(HotkeyError::Conflict);
        }
        let hotkey = shortcut.hotkey();
        if self.hotkeys.register(hotkey).is_ok() {
            self.history_hotkey = Some(hotkey);
            self.history_hotkey_failed = false;
            self.settings.clipboard.hotkey = shortcut.canonical();
            Ok(())
        } else {
            self.resume_history_hotkey();
            Err(HotkeyError::Register)
        }
    }

    pub fn is_history_hotkey(&self, id: u32) -> bool {
        self.history_hotkey.is_some_and(|hotkey| hotkey.id() == id)
    }

    /// Starts the keyboard hook that serves the Windows key and the capture shortcut, or stops
    /// it when both are `None`. One hook serves both, so it is made again whenever either changes.
    pub fn set_keys(
        &mut self,
        on_win: Option<Box<dyn Fn() + Send>>,
        on_snip: Option<Box<dyn Fn() + Send>>,
    ) -> Result<(), String> {
        self.winkey = None;
        self.winkey_error.clear();
        if on_win.is_none() && on_snip.is_none() {
            return Ok(());
        }
        let actions = KeyActions { on_win, on_snip };
        match WinKeyHook::start(actions) {
            Ok(hook) => {
                self.winkey = Some(hook);
                self.winkey_error.clear();
                Ok(())
            }
            Err(error) => {
                self.winkey_error = error.to_string();
                Err(self.winkey_error.clone())
            }
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        settings::save(&self.path, &self.settings)
    }
}

/// Bundled translation for a language setting: "pt_BR", or "" for the English source text.
pub fn translation(language: Language) -> &'static str {
    match language {
        Language::PtBr => "pt_BR",
        Language::En => "",
        Language::System if user_language().to_ascii_lowercase().starts_with("pt") => "pt_BR",
        Language::System => "",
    }
}

/// Whether the interface is in English, which also picks the 12-hour clock.
pub fn is_english(language: Language) -> bool {
    translation(language).is_empty()
}

pub fn apply_language(language: Language) {
    let _ = slint::select_bundled_translation(translation(language));
}

pub fn digit_separator(language: Language) -> char {
    if translation(language) == "pt_BR" {
        '.'
    } else {
        ','
    }
}

pub fn decimal_separator(language: Language) -> char {
    if translation(language) == "pt_BR" {
        ','
    } else {
        '.'
    }
}

pub fn calc_locale(language: Language) -> tex_calc::Locale {
    if translation(language) == "pt_BR" {
        tex_calc::Locale::Pt
    } else {
        tex_calc::Locale::En
    }
}

pub fn color_scheme(theme: Theme) -> ColorScheme {
    match theme {
        Theme::Light => ColorScheme::Light,
        Theme::Dark => ColorScheme::Dark,
        Theme::System if system_uses_dark_theme() => ColorScheme::Dark,
        Theme::System => ColorScheme::Light,
    }
}

pub fn search_options(search: &Search) -> SearchOptions {
    SearchOptions {
        include_hidden: search.include_hidden,
        include_system: search.include_system,
        excluded_folders: search.excluded_folders.clone(),
        show_apps: search.show_apps,
        show_files: search.show_files,
        show_folders: search.show_folders,
    }
}

/// Whether copies are kept: until the onboarding is done the capture stays paused, since one
/// of its questions is whether Tex may keep what is copied.
pub fn capture_paused(settings: &Settings) -> bool {
    settings.clipboard.paused || !settings.general.onboarding_done
}

/// The worker's settings, paused as [`capture_paused`] says.
pub fn client_settings(settings: &Settings) -> ClientSettings {
    let clipboard = &settings.clipboard;
    let mut capture = clipboard.capture_settings();
    capture.paused = capture_paused(settings);
    ClientSettings {
        capture,
        retention: clipboard.retention(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_captured_before_the_onboarding_is_done() {
        let mut settings = Settings::default();
        assert!(client_settings(&settings).capture.paused);
        settings.general.onboarding_done = true;
        assert!(!client_settings(&settings).capture.paused);
        settings.clipboard.paused = true;
        assert!(client_settings(&settings).capture.paused);
        assert_eq!(
            client_settings(&settings).retention,
            settings.clipboard.retention()
        );
    }

    #[test]
    fn a_tray_click_right_after_the_popup_closed_keeps_it_closed() {
        let now = Instant::now();
        assert!(!tray_click_closes(None, now));
        assert!(tray_click_closes(
            Some(now),
            now + Duration::from_millis(100)
        ));
        assert!(!tray_click_closes(Some(now), now + Duration::from_secs(1)));
    }

    #[test]
    fn the_two_shortcuts_cannot_be_the_same() {
        let mut settings = Settings::default();
        settings.general.hotkey = "ctrl+alt+shift+f23".into();
        settings.clipboard.hotkey = "ctrl+alt+shift+f24".into();
        let hotkeys = GlobalHotKeyManager::new().unwrap();
        let mut app = AppState::new(
            settings,
            PathBuf::new(),
            Favorites::default(),
            Usage::default(),
            hotkeys,
        );
        let history = app.history_shortcut();
        assert_eq!(app.apply_hotkey(&history), Err(HotkeyError::Conflict));
        assert_eq!(app.settings.general.hotkey, "ctrl+alt+shift+f23");
        let tex = app.shortcut();
        assert_eq!(app.apply_history_hotkey(&tex), Err(HotkeyError::Conflict));
        assert_eq!(app.settings.clipboard.hotkey, "ctrl+alt+shift+f24");
        assert!(app.is_history_hotkey(history.hotkey().id()) || app.history_hotkey_failed);
        assert!(!app.is_history_hotkey(tex.hotkey().id()));
        app.suspend_hotkey();
        app.suspend_history_hotkey();
    }
}
