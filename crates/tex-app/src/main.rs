#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod app;
mod capture;
mod capture_cmd;
mod catalog;
mod clipboard_client;
mod cmd_match;
mod editor;
mod editor_client;
mod favorites;
mod frame;
mod gen_cmd;
mod gen_settings;
mod history;
mod hud;
mod icons;
mod image_cache;
mod mask_cmd;
mod mask_settings;
mod meta_client;
mod onboarding;
mod passive;
mod placement;
mod random;
mod reader;
mod reader_client;
mod results;
mod search_client;
mod settings;
mod shortcut;
#[cfg(debug_assertions)]
mod snapshot;
mod snip_client;
mod store;
mod store_client;
mod sys_cmd;
mod text_cmd;
mod theme;
mod tools;
mod update;
mod update_client;
mod usage;
mod window_cmd;

use std::cell::RefCell;
use std::collections::HashSet;
use std::error::Error;
use std::io;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use slint::language::ColorScheme;
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::winit::platform::windows::WindowExtWindows;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{
    CloseRequestResponse, ComponentHandle, Image, Model, ModelRc, PhysicalPosition, Rgba8Pixel,
    SharedPixelBuffer, SharedString, StandardListViewItem, VecModel, Weak,
};
use tex_clipboard::{
    Content, Detail, DetailBody, EditError, HistoryFilter, Kind, Preview, Rgba, Summary,
    decode_png, rgba_to_dib,
};
use tex_ipc::{Filter, VolumeState, VolumeStatus};
use tex_mask::{Builtin, GenSource};
use tex_platform::{BinInfo, SystemAction, hibernate_allowed, recycle_bin, run_system};
use tex_platform::{
    ClipboardWatcher, IconPixels, LocalTime, SingleInstance, catch_windows_key, foreground_window,
    local_time, lock_foreground, open_path, open_path_as_admin, paste_into, pick_file, pick_folder,
    primary_work_area, restore_foreground, reveal_in_folder, round_corners, shape_tabbed_window,
    take_foreground, work_area_under_cursor, write_image, write_text,
};
use tex_platform::{maximize_window, monitors, place_window, restore_window, window_info};

use crate::app::{AppState, HotkeyError, with_app};
use crate::catalog::{Available, browse_term};
use crate::clipboard_client::{
    ClipboardClient, Command as ClipboardCommand, Event as ClipboardEvent, PAGE_SIZE, SEARCH_LIMIT,
    history_folder, now_ms,
};
use crate::favorites::{Favorite, Favorites};
use crate::history::{HistoryList, day_starts_through, size_parts, source_name, when_parts};
use crate::icons::{IconCache, IconLoader, IconState};
use crate::meta_client::{CACHE_SIZE as META_CACHE_SIZE, MetaCache, MetaLoader, wants_meta};
use crate::onboarding::{Onboarding, Outcome};
use crate::random::OsRandom;
use crate::results::{
    Category, Row, Selection, Totals, age, browse_rows, build_rows, file_icon, group_available,
    group_digits, header_counts, header_totals, home_rows, initial_selection, nearest_item,
    readable, ready_summary, short_path, status_parts, step_selection, step_with_answer,
    suggested_flags, wants_icon, window_available, with_commands, with_favorites,
};
use crate::search_client::{Command, Event, Latest, SearchClient};
use crate::settings::{
    Animations, CLEANUP_DAYS, Cleanup, EnterAction, ITEM_SIZES_MB, KeepSearch, Language, OnPick,
    PASSWORD_LENGTHS, PopupMonitor, STORAGE_LIMITS_MB, Settings, Theme, settings_path,
};
use crate::shortcut::Shortcut;
use crate::store_client::StoreClient;
use crate::theme::{Art, Design, DesignChoice};
use crate::update_client::{UpdateClient, UpdateStatus, is_stale};
use crate::usage::Usage;

slint::include_modules!();

const ICON_CACHE_SIZE: usize = 256;
const SEARCH_TAB: i32 = 1;
const CLIPBOARD_TAB: i32 = 2;
const SUGGESTIONS: usize = 5;
/// The kinds of `Popup::show-toast` for a command that failed after the popup closed.
const TOAST_COMMAND_FAILED: i32 = 4;

thread_local! {
    static ICONS: RefCell<IconCache<Image>> = RefCell::new(IconCache::new(ICON_CACHE_SIZE));
    static META: RefCell<MetaCache> = RefCell::new(MetaCache::new(META_CACHE_SIZE));
    static HISTORY: RefCell<Option<HistoryState>> = const { RefCell::new(None) };
    static ONBOARDING: RefCell<Option<Onboarding>> = const { RefCell::new(None) };
    static UPDATES: RefCell<Option<Updates>> = const { RefCell::new(None) };
    static PANEL: RefCell<PanelState> = RefCell::new(PanelState::default());
    static REOPEN: RefCell<Option<(Windows, SearchClient)>> = const { RefCell::new(None) };
}

/// The Ctrl+K panel of the popup: all the actions of the selected row and the ones the filter
/// leaves visible, in the order the panel shows them.
#[derive(Default)]
struct PanelState {
    entries: Vec<actions::Entry>,
    visible: Vec<usize>,
    swapped: bool,
    favorite: bool,
}

static STORE: OnceLock<StoreClient> = OnceLock::new();
static ICON_LOADER: OnceLock<IconLoader> = OnceLock::new();
static META_LOADER: OnceLock<MetaLoader> = OnceLock::new();

fn icon_loader() -> &'static IconLoader {
    ICON_LOADER.get().expect("icon loader started")
}

fn store() -> &'static StoreClient {
    STORE.get_or_init(StoreClient::start)
}

/// Weak handles to every window, cheap to clone into callbacks and across threads.
#[derive(Clone)]
struct Windows {
    popup: Weak<Popup>,
    about: Weak<AboutWindow>,
    settings: Weak<SettingsWindow>,
    history: Weak<HistoryWindow>,
    tray: Weak<TexTray>,
    onboarding: Weak<OnboardingWindow>,
}

/// The history window's rows and what it waits for from the clipboard worker.
struct HistoryState {
    client: ClipboardClient,
    list: HistoryList,
    rows: Rc<VecModel<HistoryRow>>,
    search: Option<u64>,
    more: bool,
    loading_more: bool,
    shown: Option<i64>,
    requested: Option<i64>,
    content: Option<(i64, Option<Content>)>,
    pick: Option<(i64, bool)>,
    edit: Option<(i64, String)>,
    unavailable: String,
}

/// The update worker, the last status it reported and when this process last checked.
struct Updates {
    client: UpdateClient,
    status: UpdateStatus,
    checked_at: Option<Instant>,
}

/// Runs `f` on the history state. Never call into Slint callbacks from inside.
fn with_history<R>(f: impl FnOnce(&mut HistoryState) -> R) -> R {
    HISTORY.with_borrow_mut(|history| f(history.as_mut().expect("history state initialized")))
}

/// Runs `f` on the update state. Never call into Slint from inside.
fn with_updates<R>(f: impl FnOnce(&mut Updates) -> R) -> R {
    UPDATES.with_borrow_mut(|updates| f(updates.as_mut().expect("update state initialized")))
}

/// Runs `f` on the onboarding while it is open.
fn with_onboarding<R>(f: impl FnOnce(&mut Onboarding) -> R) -> Option<R> {
    ONBOARDING.with_borrow_mut(|onboarding| onboarding.as_mut().map(f))
}

fn main() -> Result<(), Box<dyn Error>> {
    #[cfg(debug_assertions)]
    if let Some(folder) = std::env::args()
        .skip_while(|arg| arg != "--snapshot")
        .nth(1)
    {
        return snapshot::run(std::path::Path::new(&folder));
    }
    let path = settings_path();
    let upgrade = path.exists();
    let settings = settings::load_or_first_run(&path);
    if std::env::args().any(|arg| arg == "--autostart") && !settings.general.start_with_windows {
        return Ok(());
    }
    let Some(_instance) = SingleInstance::acquire("Local\\Tex.SingleInstance")? else {
        return Ok(());
    };

    passive::select_backend()?;

    let popup = Popup::new()?;
    let about = AboutWindow::new()?;
    let settings_window = SettingsWindow::new()?;
    let history = HistoryWindow::new()?;
    let tray = TexTray::new()?;
    let onboarding = OnboardingWindow::new()?;
    hud::create()?;
    about.set_version(env!("CARGO_PKG_VERSION").into());
    settings_window.set_version(env!("CARGO_PKG_VERSION").into());
    let windows = Windows {
        popup: popup.as_weak(),
        about: about.as_weak(),
        settings: settings_window.as_weak(),
        history: history.as_weak(),
        tray: tray.as_weak(),
        onboarding: onboarding.as_weak(),
    };

    let favorites = settings::load_toml(&favorites::favorites_path(), Favorites::from_toml);
    let usage = settings::load_toml(&usage::usage_path(), Usage::from_toml);
    app::init(AppState::new(
        settings,
        path,
        favorites,
        usage,
        GlobalHotKeyManager::new()?,
    ));
    let language = with_app(|app| app.settings.general.language);
    app::apply_language(language);
    apply_theme(&windows);
    with_app(|app| apply_categories(&popup, &app.settings));

    let clipboard = ClipboardClient::start(
        history_folder(),
        with_app(|app| app::client_settings(&app.settings)),
        {
            let windows = windows.clone();
            move |event| {
                let windows = windows.clone();
                let _ = slint::invoke_from_event_loop(move || clipboard_event(&windows, event));
            }
        },
    );
    let rows = Rc::new(VecModel::default());
    history.set_rows(ModelRc::from(rows.clone()));
    HISTORY.with_borrow_mut(|state| {
        *state = Some(HistoryState {
            client: clipboard.clone(),
            list: HistoryList::default(),
            rows,
            search: None,
            more: false,
            loading_more: false,
            shown: None,
            requested: None,
            content: None,
            pick: None,
            edit: None,
            unavailable: String::new(),
        });
    });
    let _watcher = match ClipboardWatcher::start(
        {
            let clipboard = clipboard.clone();
            move |formats| clipboard.wanted(formats)
        },
        {
            let clipboard = clipboard.clone();
            move |clip| clipboard.send(ClipboardCommand::Captured(clip))
        },
    ) {
        Ok(watcher) => Some(watcher),
        Err(error) => {
            with_app(|app| app.capture_error = error.to_string());
            None
        }
    };
    tray.set_paused(with_app(|app| app::capture_paused(&app.settings)));

    let _ = ICON_LOADER.set(IconLoader::start({
        let popup = popup.as_weak();
        move |path, pixels| {
            let _ = popup.upgrade_in_event_loop(move |popup| icon_loaded(&popup, path, pixels));
        }
    }));
    let _ = META_LOADER.set(MetaLoader::start({
        let popup = popup.as_weak();
        move |generation, answers| {
            let _ =
                popup.upgrade_in_event_loop(move |popup| meta_loaded(&popup, generation, answers));
        }
    }));
    store();

    let latest = Latest::default();
    let client = SearchClient::start(
        std::env::var("USERPROFILE").unwrap_or_default(),
        latest.clone(),
        {
            let windows = windows.clone();
            move |event| {
                let windows = windows.clone();
                let latest = latest.clone();
                let _ = slint::invoke_from_event_loop(move || show_event(&windows, event, &latest));
            }
        },
    );

    with_app(|app| {
        app.resume_hotkey();
        app.resume_history_hotkey();
    });
    GlobalHotKeyEvent::set_event_handler(Some({
        let windows = windows.clone();
        let client = client.clone();
        move |event: GlobalHotKeyEvent| {
            if event.state != HotKeyState::Pressed {
                return;
            }
            let windows = windows.clone();
            let client = client.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if with_app(|app| app.is_history_hotkey(event.id)) {
                    toggle_history(&windows);
                } else {
                    toggle_popup(&windows, &client);
                }
            });
        }
    }));
    let mut keys = with_app(|app| app.settings.clone());
    keys_for(&mut keys, &windows, &client);
    with_app(|app| app.settings = keys);

    wire_popup(&popup, &windows, &client);
    wire_settings(&settings_window, &windows, &client);
    wire_history(&history, &windows, &client);
    wire_onboarding(&onboarding, &windows, &client);
    for window in [
        about.window(),
        settings_window.window(),
        onboarding.window(),
    ] {
        let windows = windows.clone();
        window.on_winit_window_event(move |window, event| {
            if matches!(event, WindowEvent::ThemeChanged(_)) {
                theme_changed(&windows);
            }
            if matches!(event, WindowEvent::Resized(_))
                && let Some(settings) = windows.settings.upgrade()
                && std::ptr::eq(settings.window(), window)
            {
                let maximized = window
                    .with_winit_window(|w| w.is_maximized())
                    .unwrap_or(false);
                settings.set_window_maximized(maximized);
            }
            EventResult::Propagate
        });
    }

    let updates = UpdateClient::start(history_folder().join("updates"), {
        let windows = windows.clone();
        move |status| {
            let windows = windows.clone();
            let _ = slint::invoke_from_event_loop(move || update_status(&windows, status));
        }
    });
    UPDATES.with_borrow_mut(|state| {
        *state = Some(Updates {
            client: updates,
            status: UpdateStatus::Idle,
            checked_at: None,
        });
    });
    if with_app(|app| app.settings.general.auto_update) {
        check_updates(&windows);
    }

    tray.on_open({
        let windows = windows.clone();
        let client = client.clone();
        move || show_popup(&windows, &client)
    });
    tray.on_toggle({
        let windows = windows.clone();
        let client = client.clone();
        move || tray_toggle(&windows, &client)
    });
    tray.on_history({
        let windows = windows.clone();
        move || show_history(&windows)
    });
    tray.on_settings({
        let windows = windows.clone();
        let client = client.clone();
        move || show_settings(&windows, &client, None)
    });
    tray.on_about({
        let windows = windows.clone();
        move || {
            apply_theme(&windows);
            if let Some(about) = windows.about.upgrade() {
                let _ = about.show();
            }
        }
    });
    tray.on_toggle_pause({
        let windows = windows.clone();
        move || toggle_pause(&windows)
    });
    tray.on_quit(|| {
        let _ = slint::quit_event_loop();
    });
    tray.on_install_update({
        let windows = windows.clone();
        move || install_update(&windows)
    });
    reader_client::reload_catalog();
    tray.show()?;
    if !with_app(|app| app.settings.general.onboarding_done) {
        start_onboarding(&windows, upgrade);
    }

    #[cfg(debug_assertions)]
    if let Some(path) = std::env::args().skip_while(|arg| arg != "--read").nth(1) {
        reader_client::open(&windows, std::path::Path::new(&path));
    }

    slint::run_event_loop_until_quit()?;
    Ok(())
}

/// Flips the pause the tray shows; until the onboarding is done that is always "paused", so it saves "resumed".
fn toggle_pause(windows: &Windows) {
    let (old, new) = with_app(|app| {
        let old = app.settings.clone();
        app.settings.clipboard.paused = !app::capture_paused(&old);
        (old, app.settings.clone())
    });
    if let Some(window) = windows.settings.upgrade() {
        save_settings(&window);
    }
    clipboard_changed(windows);
    sync_onboarding(windows, &old, &new);
}

/// Starts a check unless one is running or the onboarding has not finished.
fn check_updates(windows: &Windows) {
    if !with_app(|app| app.settings.general.onboarding_done) {
        return;
    }
    let status = with_updates(|updates| {
        (!updates.status.busy()).then(|| {
            updates.checked_at = Some(Instant::now());
            updates.status = UpdateStatus::Checking;
            updates.client.check();
            updates.status.clone()
        })
    });
    if let Some(status) = status {
        show_update_status(windows, &status);
    }
}

fn check_updates_if_stale(windows: &Windows) {
    let auto = with_app(|app| app.settings.general.auto_update);
    if auto && with_updates(|updates| is_stale(updates.checked_at, Instant::now())) {
        check_updates(windows);
    }
}

fn install_update(windows: &Windows) {
    let status = with_updates(|updates| {
        let version = updates.status.ready_version()?.to_owned();
        updates.status = UpdateStatus::Installing(version);
        updates.client.apply();
        Some(updates.status.clone())
    });
    if let Some(status) = status {
        show_update_status(windows, &status);
    }
}

fn update_status(windows: &Windows, status: UpdateStatus) {
    with_updates(|updates| updates.status = status.clone());
    show_update_status(windows, &status);
}

fn show_update_status(windows: &Windows, status: &UpdateStatus) {
    let (state, version) = status.parts();
    if let Some(tray) = windows.tray.upgrade() {
        tray.set_update_version(status.ready_version().unwrap_or_default().into());
    }
    if let Some(window) = windows.settings.upgrade() {
        window.set_update_state(state);
        window.set_update_version(version.into());
    }
}

fn open_from_key(windows: &Windows, client: &SearchClient) {
    let windows = windows.clone();
    let client = client.clone();
    let _ = slint::invoke_from_event_loop(move || toggle_popup(&windows, &client));
}

fn winkey_handler(windows: &Windows, client: &SearchClient) -> impl Fn() + Send + 'static {
    let windows = windows.clone();
    let client = client.clone();
    move || open_from_key(&windows, &client)
}

fn snip_handler() -> impl Fn() + Send + 'static {
    || {
        let _ = slint::invoke_from_event_loop(|| snip_client::start(false));
    }
}

/// Starts the keyboard hook for the Windows key and the capture shortcut, the ones that are on.
/// When it cannot start, the ones that were on are turned off in `settings`.
fn keys_for(settings: &mut Settings, windows: &Windows, client: &SearchClient) {
    let on_win = settings
        .winkey_active()
        .then(|| Box::new(winkey_handler(windows, client)) as Box<dyn Fn() + Send>);
    let on_snip = settings
        .snip_active()
        .then(|| Box::new(snip_handler()) as Box<dyn Fn() + Send>);
    if with_app(|app| app.set_keys(on_win, on_snip)).is_err() {
        if settings.winkey_active() {
            settings.general.windows_key = false;
        }
        if settings.snip_active() {
            settings.general.capture_shortcut = false;
        }
    }
}

fn wire_popup(popup: &Popup, windows: &Windows, client: &SearchClient) {
    REOPEN.with_borrow_mut(|reopen| *reopen = Some((windows.clone(), client.clone())));
    popup.on_dismissed({
        let popup = popup.as_weak();
        move || {
            if let Some(popup) = popup.upgrade()
                && !disarm(&popup)
            {
                close_popup(&popup);
            }
        }
    });
    popup.window().on_winit_window_event({
        let popup = popup.as_weak();
        let windows = windows.clone();
        move |_, event| {
            match event {
                WindowEvent::Focused(false) => {
                    let _ = popup.upgrade_in_event_loop(|popup| hide_popup(&popup));
                }
                WindowEvent::ThemeChanged(_) => theme_changed(&windows),
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    let _ = popup.upgrade_in_event_loop(|popup| {
                        shape_window(
                            popup.window(),
                            popup.get_tab_width(),
                            popup.get_tab_height(),
                        );
                    });
                }
                _ => {}
            }
            EventResult::Propagate
        }
    });
    popup.on_query_edited({
        let popup = popup.as_weak();
        let client = client.clone();
        move |_| {
            if let Some(popup) = popup.upgrade() {
                settle_chip(&popup);
                disarm(&popup);
                search(&popup, &client);
            }
        }
    });
    popup.on_chip_removed({
        let popup = popup.as_weak();
        let client = client.clone();
        move || {
            if let Some(popup) = popup.upgrade() {
                remove_chip(&popup);
                disarm(&popup);
                search(&popup, &client);
            }
        }
    });
    popup.on_filter_changed({
        let popup = popup.as_weak();
        let client = client.clone();
        move |_| {
            if let Some(popup) = popup.upgrade() {
                disarm(&popup);
                search(&popup, &client);
            }
        }
    });
    popup.on_step({
        let popup = popup.as_weak();
        move |step| {
            if let Some(popup) = popup.upgrade() {
                disarm(&popup);
                move_selection(&popup, step);
            }
        }
    });
    popup.on_select({
        let popup = popup.as_weak();
        move |index| {
            if let Some(popup) = popup.upgrade() {
                if index != popup.get_selected() {
                    disarm(&popup);
                }
                if popup.get_mask_mode() {
                    select_mask(&popup, usize::try_from(index).ok().map(Selection::Row));
                } else {
                    popup.set_selected(index);
                    popup.set_answer_selected(false);
                }
            }
        }
    });
    popup.on_select_answer({
        let popup = popup.as_weak();
        move || {
            if let Some(popup) = popup.upgrade() {
                disarm(&popup);
                if popup.get_mask_mode() {
                    if popup.get_has_mask_card() {
                        select_mask(&popup, Some(Selection::Answer));
                    }
                } else if popup.get_has_answer() {
                    popup.set_answer_selected(true);
                    popup.set_selected(-1);
                }
            }
        }
    });
    popup.on_copy_answer({
        let popup = popup.as_weak();
        move || {
            if let Some(popup) = popup.upgrade() {
                if popup.get_mask_mode() {
                    copy_mask(&popup);
                } else if popup.get_has_answer() {
                    let _ = write_text(&popup.get_answer().copy);
                    close_popup(&popup);
                    hud::show(hud::Message::Copied);
                }
            }
        }
    });
    popup.on_activate({
        let popup = popup.as_weak();
        let client = client.clone();
        move |index, alternate, repeat| {
            if let Some(popup) = popup.upgrade() {
                if popup.get_mask_mode() {
                    activate_mask(&popup, index, &client);
                } else {
                    activate(&popup, &client, index, alternate, repeat);
                }
            }
        }
    });
    popup.on_toggle_favorite({
        let popup = popup.as_weak();
        move |index| {
            if let Some(popup) = popup.upgrade() {
                toggle_favorite(&popup, index);
            }
        }
    });
    popup.on_remove_suggestion({
        let popup = popup.as_weak();
        move |index| {
            if let Some(popup) = popup.upgrade() {
                remove_suggestion(&popup, index);
            }
        }
    });
    popup.on_read({
        let popup = popup.as_weak();
        let windows = windows.clone();
        move |index| {
            if let Some(popup) = popup.upgrade() {
                read_row(&popup, &windows, index);
            }
        }
    });
    popup.on_copy_path({
        let popup = popup.as_weak();
        move |index| {
            if let Some(popup) = popup.upgrade() {
                copy_path(&popup, index);
            }
        }
    });
    popup.on_open_admin({
        let popup = popup.as_weak();
        move |index| {
            if let Some(popup) = popup.upgrade() {
                open_as_admin(&popup, index);
            }
        }
    });
    popup.on_actions_requested({
        let popup = popup.as_weak();
        move || {
            if let Some(popup) = popup.upgrade() {
                open_actions(&popup);
            }
        }
    });
    popup.on_panel_filter_edited({
        let popup = popup.as_weak();
        move |text| {
            if let Some(popup) = popup.upgrade() {
                popup.set_panel_rows(filter_actions(&popup, &text));
            }
        }
    });
    popup.on_panel_run({
        let popup = popup.as_weak();
        let windows = windows.clone();
        move |index| {
            if let Some(popup) = popup.upgrade() {
                run_action(&popup, &windows, index);
            }
        }
    });
    popup.on_open_settings({
        let windows = windows.clone();
        let client = client.clone();
        move || {
            if let Some(popup) = windows.popup.upgrade() {
                hide_popup(&popup);
            }
            show_settings(&windows, &client, None);
        }
    });
}

fn wire_settings(window: &SettingsWindow, windows: &Windows, client: &SearchClient) {
    frame::wire_frame!(window);
    window.on_edited({
        let windows = windows.clone();
        let client = client.clone();
        move || settings_edited(&windows, &client)
    });
    window.on_check_updates({
        let windows = windows.clone();
        move || check_updates(&windows)
    });
    window.on_install_update({
        let windows = windows.clone();
        move || install_update(&windows)
    });
    window.on_redo_onboarding({
        let windows = windows.clone();
        move || redo_onboarding(&windows)
    });
    window.on_clear_usage(|| {
        with_app(|app| {
            app.usage.clear();
            app.save_usage();
        });
    });
    window.on_change_hotkey({
        let window = window.as_weak();
        move || {
            suspend_hotkeys();
            if let Some(window) = window.upgrade() {
                window.set_hotkey_error(0);
                window.set_recording(true);
            }
        }
    });
    window.on_cancel_recording({
        let window = window.as_weak();
        move || {
            resume_hotkeys();
            if let Some(window) = window.upgrade() {
                window.set_recording(false);
            }
        }
    });
    window.on_shortcut_captured({
        let window = window.as_weak();
        move |text, ctrl, alt, shift, win| {
            let Some(window) = window.upgrade() else {
                return;
            };
            if let Some(shortcut) = Shortcut::from_slint(&text, ctrl, alt, shift, win) {
                change_hotkey(&window, &shortcut);
            }
        }
    });
    window.on_reset_hotkey({
        let window = window.as_weak();
        move || {
            if let (Some(window), Some(shortcut)) =
                (window.upgrade(), Shortcut::parse(settings::DEFAULT_HOTKEY))
            {
                change_hotkey(&window, &shortcut);
            }
        }
    });
    window.on_add_folder({
        let windows = windows.clone();
        move || {
            let Some(title) = windows
                .settings
                .upgrade()
                .map(|window| window.get_folder_picker_title())
            else {
                return;
            };
            let windows = windows.clone();
            pick_folder(&title, move |folder| {
                let Some(folder) = folder else {
                    return;
                };
                let _ = slint::invoke_from_event_loop(move || {
                    with_app(|app| {
                        app.settings.search.excluded_folders.push(folder);
                        app.settings.normalize();
                    });
                    folders_changed(&windows);
                });
            });
        }
    });
    window.on_remove_folder({
        let windows = windows.clone();
        move |index| {
            with_app(|app| {
                if let Ok(index) = usize::try_from(index)
                    && index < app.settings.search.excluded_folders.len()
                {
                    app.settings.search.excluded_folders.remove(index);
                }
            });
            folders_changed(&windows);
        }
    });
    window.on_refresh_drives({
        let client = client.clone();
        move || client.send(Command::Status)
    });
    wire_clipboard_tab(window, windows);
    wire_masks_tab(window, windows);
    wire_generators_tab(window, windows);
    window.on_catalog_edited({
        let window = window.as_weak();
        move || {
            if let Some(window) = window.upgrade() {
                with_app(|app| fill_catalog(&window, &app.settings, hibernate_allowed()));
            }
        }
    });
    window.window().on_close_requested({
        let window = window.as_weak();
        move || {
            if let Some(window) = window.upgrade()
                && (window.get_recording() || window.get_history_recording())
            {
                window.set_recording(false);
                window.set_history_recording(false);
                resume_hotkeys();
            }
            CloseRequestResponse::HideWindow
        }
    });
}

fn wire_clipboard_tab(window: &SettingsWindow, windows: &Windows) {
    window.on_change_history_hotkey({
        let window = window.as_weak();
        move || {
            suspend_hotkeys();
            if let Some(window) = window.upgrade() {
                window.set_history_hotkey_error(0);
                window.set_history_recording(true);
            }
        }
    });
    window.on_cancel_history_recording({
        let window = window.as_weak();
        move || {
            resume_hotkeys();
            if let Some(window) = window.upgrade() {
                window.set_history_recording(false);
            }
        }
    });
    window.on_history_shortcut_captured({
        let window = window.as_weak();
        move |text, ctrl, alt, shift, win| {
            let Some(window) = window.upgrade() else {
                return;
            };
            if let Some(shortcut) = Shortcut::from_slint(&text, ctrl, alt, shift, win) {
                change_history_hotkey(&window, &shortcut);
            }
        }
    });
    window.on_reset_history_hotkey({
        let window = window.as_weak();
        move || {
            if let (Some(window), Some(shortcut)) = (
                window.upgrade(),
                Shortcut::parse(settings::DEFAULT_HISTORY_HOTKEY),
            ) {
                change_history_hotkey(&window, &shortcut);
            }
        }
    });
    window.on_add_app({
        let windows = windows.clone();
        move || {
            let Some((title, filter)) = windows.settings.upgrade().map(|window| {
                (
                    window.get_app_picker_title(),
                    window.get_app_picker_filter(),
                )
            }) else {
                return;
            };
            let windows = windows.clone();
            pick_file(&title, &filter, move |path| {
                let Some(path) = path else {
                    return;
                };
                let _ = slint::invoke_from_event_loop(move || {
                    with_app(|app| {
                        app.settings.clipboard.ignored_apps.push(path);
                        app.settings.normalize();
                    });
                    ignored_apps_changed(&windows);
                });
            });
        }
    });
    window.on_remove_app({
        let windows = windows.clone();
        move |index| {
            with_app(|app| {
                if let Ok(index) = usize::try_from(index)
                    && index < app.settings.clipboard.ignored_apps.len()
                {
                    app.settings.clipboard.ignored_apps.remove(index);
                }
            });
            ignored_apps_changed(&windows);
        }
    });
    window.on_clear_history(|| send_history(ClipboardCommand::Clear));
}

fn wire_masks_tab(window: &SettingsWindow, windows: &Windows) {
    window.on_check_mask(|index, name, pattern| {
        let index = usize::try_from(index).ok();
        let entries = with_app(|app| app.settings.mask_entries());
        mask_settings::check(&entries, index, name.as_str(), pattern.as_str())
    });
    window.on_mask_add({
        let windows = windows.clone();
        move |name, pattern| {
            let accepted = change_masks(&windows, |entries| {
                if mask_settings::check(entries, None, name.as_str(), pattern.as_str()) != 0 {
                    return false;
                }
                entries.push(settings::MaskEntry {
                    name: name.to_string(),
                    pattern: pattern.to_string(),
                });
                true
            });
            if accepted && let Some(window) = windows.settings.upgrade() {
                window.set_new_name("".into());
                window.set_new_pattern("".into());
            }
        }
    });
    window.on_mask_edit({
        let windows = windows.clone();
        move |index, name, pattern| {
            let Ok(index) = usize::try_from(index) else {
                return;
            };
            let accepted = change_masks(&windows, |entries| {
                if index >= entries.len()
                    || mask_settings::check(entries, Some(index), name.as_str(), pattern.as_str())
                        != 0
                {
                    return false;
                }
                entries[index] = settings::MaskEntry {
                    name: name.to_string(),
                    pattern: pattern.to_string(),
                };
                true
            });
            if accepted && let Some(window) = windows.settings.upgrade() {
                window.set_editing_mask(-1);
            }
        }
    });
    window.on_mask_delete({
        let windows = windows.clone();
        move |index| {
            let Ok(index) = usize::try_from(index) else {
                return;
            };
            let accepted = change_masks(&windows, |entries| {
                if index >= entries.len() {
                    return false;
                }
                entries.remove(index);
                true
            });
            if accepted && let Some(window) = windows.settings.upgrade() {
                let editing = mask_settings::editing_after_delete(window.get_editing_mask(), index);
                window.set_editing_mask(editing);
            }
        }
    });
    window.on_masks_restore({
        let windows = windows.clone();
        move || {
            let Some(window) = windows.settings.upgrade() else {
                return;
            };
            with_app(|app| app.settings.restore_masks());
            window.set_editing_mask(-1);
            masks_changed(&window);
        }
    });
}

fn wire_generators_tab(window: &SettingsWindow, windows: &Windows) {
    window.on_check_generator(|index, name, pattern| {
        let index = usize::try_from(index).ok();
        let entries = with_app(|app| app.settings.generator_entries(english(&app.settings)));
        gen_settings::check(&entries, index, name.as_str(), pattern.as_str())
    });
    window.on_generator_add({
        let windows = windows.clone();
        move |name, pattern| {
            let accepted = change_generators(&windows, |entries| {
                if gen_settings::check(entries, None, name.as_str(), pattern.as_str()) != 0 {
                    return false;
                }
                entries.push(settings::GeneratorEntry {
                    name: name.to_string(),
                    source: GenSource::Pattern(pattern.to_string()),
                });
                true
            });
            if accepted && let Some(window) = windows.settings.upgrade() {
                window.set_gen_new_name("".into());
                window.set_gen_new_pattern("".into());
            }
        }
    });
    window.on_generator_edit({
        let windows = windows.clone();
        move |index, name, pattern| {
            let Ok(index) = usize::try_from(index) else {
                return;
            };
            let accepted = change_generators(&windows, |entries| {
                if index >= entries.len()
                    || gen_settings::check(entries, Some(index), name.as_str(), pattern.as_str())
                        != 0
                {
                    return false;
                }
                let source = if matches!(entries[index].source, GenSource::Builtin(_)) {
                    entries[index].source.clone()
                } else {
                    GenSource::Pattern(pattern.to_string())
                };
                entries[index] = settings::GeneratorEntry {
                    name: name.to_string(),
                    source,
                };
                true
            });
            if accepted && let Some(window) = windows.settings.upgrade() {
                window.set_editing_generator(-1);
            }
        }
    });
    window.on_generator_delete({
        let windows = windows.clone();
        move |index| {
            let Ok(index) = usize::try_from(index) else {
                return;
            };
            let accepted = change_generators(&windows, |entries| {
                if index >= entries.len() {
                    return false;
                }
                entries.remove(index);
                true
            });
            if accepted && let Some(window) = windows.settings.upgrade() {
                let editing =
                    mask_settings::editing_after_delete(window.get_editing_generator(), index);
                window.set_editing_generator(editing);
            }
        }
    });
    window.on_generators_restore({
        let windows = windows.clone();
        move || {
            let Some(window) = windows.settings.upgrade() else {
                return;
            };
            with_app(|app| app.settings.restore_generators());
            window.set_editing_generator(-1);
            generators_changed(&window);
        }
    });
}

/// While a shortcut is recorded neither one is registered, so pressing the other one is
/// recorded (and refused) instead of opening its window.
fn suspend_hotkeys() {
    with_app(|app| {
        app.suspend_hotkey();
        app.suspend_history_hotkey();
    });
}

fn resume_hotkeys() {
    with_app(|app| {
        app.resume_hotkey();
        app.resume_history_hotkey();
    });
}

/// The error shown under a shortcut: when the previous one could not be registered either,
/// nothing was kept and the shortcut is not active.
fn hotkey_error(result: Result<(), HotkeyError>, previous_failed: bool) -> i32 {
    match result {
        Ok(()) => 0,
        Err(HotkeyError::Register) if previous_failed => 3,
        Err(HotkeyError::Register) => 1,
        Err(HotkeyError::Conflict) => 2,
    }
}

fn keys_model(shortcut: &Shortcut) -> ModelRc<SharedString> {
    let keys: Vec<SharedString> = shortcut
        .display_keys()
        .into_iter()
        .map(Into::into)
        .collect();
    ModelRc::new(VecModel::from(keys))
}

fn change_history_hotkey(window: &SettingsWindow, shortcut: &Shortcut) {
    let result = with_app(|app| app.apply_history_hotkey(shortcut));
    resume_hotkeys();
    window.set_history_recording(false);
    window.set_history_hotkey_error(hotkey_error(
        result,
        with_app(|app| app.history_hotkey_failed),
    ));
    window.set_history_hotkey_text(with_app(|app| app.history_shortcut().display()).into());
    window.set_history_hotkey_keys(with_app(|app| keys_model(&app.history_shortcut())));
    if result.is_ok() {
        save_settings(window);
    }
}

fn ignored_apps_changed(windows: &Windows) {
    let Some(window) = windows.settings.upgrade() else {
        return;
    };
    window.set_selected_ignored(-1);
    with_app(|app| fill_ignored_apps(&window, &app.settings));
    save_settings(&window);
    clipboard_changed(windows);
}

/// Sends the [clipboard] settings to the worker and shows the pause state everywhere: the
/// tray and the history show whether copies are kept, the settings window the saved value.
fn clipboard_changed(windows: &Windows) {
    let (settings, paused, paste) = with_app(|app| {
        let clipboard = &app.settings.clipboard;
        (
            app::client_settings(&app.settings),
            clipboard.paused,
            clipboard.on_pick == OnPick::CopyAndPaste,
        )
    });
    let capture_paused = settings.capture.paused;
    with_history(|history| history.client.configure(settings));
    if let Some(tray) = windows.tray.upgrade() {
        tray.set_paused(capture_paused);
    }
    if let Some(history) = windows.history.upgrade() {
        history.set_paused(capture_paused);
        history.set_paste_by_default(paste);
    }
    if let Some(window) = windows.settings.upgrade() {
        window.set_paused(paused);
    }
}

fn change_hotkey(window: &SettingsWindow, shortcut: &Shortcut) {
    let result = with_app(|app| app.apply_hotkey(shortcut));
    resume_hotkeys();
    window.set_recording(false);
    window.set_hotkey_error(hotkey_error(result, with_app(|app| app.hotkey_failed)));
    window.set_hotkey_text(with_app(|app| app.shortcut().display()).into());
    window.set_hotkey_keys(with_app(|app| keys_model(&app.shortcut())));
    if result.is_ok() {
        save_settings(window);
    }
}

fn folders_changed(windows: &Windows) {
    let Some(window) = windows.settings.upgrade() else {
        return;
    };
    window.set_selected_excluded(-1);
    with_app(|app| fill_folders(&window, &app.settings));
    save_settings(&window);
}

/// Applies `change` to the mask list when it accepts, then shows and saves the list.
fn change_masks(
    windows: &Windows,
    change: impl FnOnce(&mut Vec<settings::MaskEntry>) -> bool,
) -> bool {
    let Some(window) = windows.settings.upgrade() else {
        return false;
    };
    let accepted = with_app(|app| {
        let mut entries = app.settings.mask_entries();
        let accepted = change(&mut entries);
        if accepted {
            app.settings.set_masks(entries);
        }
        accepted
    });
    if accepted {
        masks_changed(&window);
    }
    accepted
}

fn masks_changed(window: &SettingsWindow) {
    with_app(|app| fill_masks(window, &app.settings));
    save_settings(window);
}

fn fill_masks(window: &SettingsWindow, settings: &Settings) {
    let entries = settings.mask_entries();
    let rows: Vec<EntryRow> = entries
        .iter()
        .zip(mask_settings::errors(&entries))
        .map(|(entry, error)| EntryRow {
            name: entry.name.as_str().into(),
            pattern: entry.pattern.as_str().into(),
            builtin: 0,
            error,
        })
        .collect();
    window.set_masks(ModelRc::new(VecModel::from(rows)));
}

/// Applies `change` to the generator list when it accepts, then shows and saves the list.
fn change_generators(
    windows: &Windows,
    change: impl FnOnce(&mut Vec<settings::GeneratorEntry>) -> bool,
) -> bool {
    let Some(window) = windows.settings.upgrade() else {
        return false;
    };
    let accepted = with_app(|app| {
        let mut entries = app.settings.generator_entries(english(&app.settings));
        let accepted = change(&mut entries);
        if accepted {
            app.settings.set_generators(entries);
        }
        accepted
    });
    if accepted {
        generators_changed(&window);
    }
    accepted
}

fn generators_changed(window: &SettingsWindow) {
    with_app(|app| fill_generators(window, &app.settings));
    save_settings(window);
}

fn fill_generators(window: &SettingsWindow, settings: &Settings) {
    let entries = settings.generator_entries(english(settings));
    let rows: Vec<EntryRow> = entries
        .iter()
        .zip(gen_settings::errors(&entries))
        .map(|(entry, error)| {
            let pattern = match &entry.source {
                GenSource::Pattern(pattern) => pattern.as_str(),
                GenSource::Builtin(_) => "",
            };
            EntryRow {
                name: entry.name.as_str().into(),
                pattern: pattern.into(),
                builtin: builtin_code(&entry.source),
                error,
            }
        })
        .collect();
    window.set_generators(ModelRc::new(VecModel::from(rows)));
}

/// What the settings window shows for a generator: 0 for a pattern, else the built-in kind.
fn builtin_code(source: &GenSource) -> i32 {
    match source {
        GenSource::Pattern(_) => 0,
        GenSource::Builtin(Builtin::Cpf) => 1,
        GenSource::Builtin(Builtin::Cnpj) => 2,
        GenSource::Builtin(Builtin::CnpjAlpha) => 3,
        GenSource::Builtin(Builtin::Password) => 4,
    }
}

fn save_settings(window: &SettingsWindow) {
    let error = with_app(|app| app.save()).err();
    window.set_save_error(
        error
            .map(|error| error.to_string())
            .unwrap_or_default()
            .into(),
    );
}

/// Applies `new` over `old` (Windows-key hook, language, theme, categories, clipboard,
/// update check) and saves. Returns what was applied: the hook may fail and turn the Windows
/// key off.
fn apply_settings(
    windows: &Windows,
    client: &SearchClient,
    old: &Settings,
    mut new: Settings,
) -> Settings {
    if new.winkey_active() != old.winkey_active() || new.snip_active() != old.snip_active() {
        keys_for(&mut new, windows, client);
    }
    with_app(|app| app.settings = new.clone());
    if new.general.language != old.general.language {
        app::apply_language(new.general.language);
    }
    if new.general.theme != old.general.theme
        || new.general.design != old.general.design
        || new.general.animations != old.general.animations
    {
        apply_theme(windows);
    }
    if new.general.design != old.general.design {
        reshape_windows(windows);
    }
    if let Some(popup) = windows.popup.upgrade() {
        apply_categories(&popup, &new);
    }
    if let Some(window) = windows.settings.upgrade() {
        if new.general.language != old.general.language {
            fill_generators(&window, &new);
            fill_catalog(&window, &new, hibernate_allowed());
        }
        save_settings(&window);
    }
    if new.clipboard != old.clipboard || new.general.onboarding_done != old.general.onboarding_done
    {
        clipboard_changed(windows);
    }
    if new.general.language != old.general.language {
        send_history(ClipboardCommand::Usage);
    }
    let wants_updates =
        |settings: &Settings| settings.general.onboarding_done && settings.general.auto_update;
    if wants_updates(&new) && !wants_updates(old) {
        check_updates(windows);
    }
    new
}

/// Reads the settings window back, applies whatever changed and saves.
fn settings_edited(windows: &Windows, client: &SearchClient) {
    let Some(window) = windows.settings.upgrade() else {
        return;
    };
    let old = with_app(|app| app.settings.clone());
    let new = read_settings(&window, &old);
    let requested = (new.general.windows_key, new.general.capture_shortcut);
    let applied = apply_settings(windows, client, &old, new);
    if requested != (old.general.windows_key, old.general.capture_shortcut) {
        window.set_windows_key(applied.general.windows_key);
        window.set_capture_shortcut(applied.general.capture_shortcut);
        window.set_winkey_error(with_app(|app| app.winkey_error.clone()).into());
    }
    sync_onboarding(windows, &old, &applied);
}

/// Takes settings changed outside the onboarding into its answers while it is open; a new
/// theme replaces the one being previewed.
fn sync_onboarding(windows: &Windows, old: &Settings, new: &Settings) {
    if with_onboarding(|onboarding| onboarding.sync(old, new)).is_none() {
        return;
    }
    if new.general.theme != old.general.theme {
        with_app(|app| app.theme_preview = None);
        apply_theme(windows);
    }
    refresh_onboarding(windows);
}

fn theme_changed(windows: &Windows) {
    let windows = windows.clone();
    let _ = slint::invoke_from_event_loop(move || apply_theme(&windows));
}

fn rgb(value: u32) -> slint::Color {
    slint::Color::from_rgb_u8((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

fn rgba(value: theme::Rgba) -> slint::Color {
    let value = value.0;
    slint::Color::from_argb_u8(
        value as u8,
        (value >> 24) as u8,
        (value >> 16) as u8,
        (value >> 8) as u8,
    )
}

/// Copies a design into one window's `Tokens` (each window has its own copy of the global).
/// `motion` is the `[fast, base]` animation durations in milliseconds, see `theme::motion_ms`.
fn apply_design(
    tokens: &Tokens<'_>,
    artwork: &Artwork<'_>,
    design: &Design,
    dark: bool,
    motion: [u32; 2],
) {
    let c = theme::colors(design, dark);
    tokens.set_action(rgb(c.action));
    tokens.set_action_strong(rgb(c.action_strong));
    tokens.set_highlight(rgb(c.highlight));
    tokens.set_paper(rgb(c.paper));
    tokens.set_paper_2(rgb(c.paper_2));
    tokens.set_field(rgb(c.field));
    tokens.set_row_hover(rgb(c.row_hover));
    tokens.set_ink(rgb(c.ink));
    tokens.set_ink_2(rgb(c.ink_2));
    tokens.set_ink_3(rgb(c.ink_3));
    tokens.set_muted(rgb(c.muted));
    tokens.set_muted_2(rgb(c.muted_2));
    tokens.set_border(rgb(c.border));
    tokens.set_border_2(rgb(c.border_2));
    tokens.set_control_off(rgb(c.control_off));
    tokens.set_control_off_2(rgb(c.control_off_2));
    tokens.set_warn(rgb(c.warn));
    tokens.set_warn_text(rgb(c.warn_text));
    tokens.set_warn_on_ink(rgb(c.warn_on_ink));
    tokens.set_danger(rgb(c.danger));
    tokens.set_danger_hover(rgb(c.danger_hover));
    tokens.set_danger_bg(rgb(c.danger_bg));
    tokens.set_on_action(rgb(c.on_action));
    tokens.set_on_action_muted(rgb(c.on_action_muted));
    tokens.set_highlight_row(rgb(c.highlight_row));
    tokens.set_type_file(rgb(c.type_file));
    tokens.set_type_folder(rgb(c.type_folder));
    tokens.set_type_image(rgb(c.type_image));
    tokens.set_type_app(rgb(c.type_app));
    tokens.set_scrollbar(rgb(c.scrollbar));
    tokens.set_banner(rgb(c.banner));
    tokens.set_banner_ink(rgb(c.banner_ink));
    tokens.set_banner_ink_2(rgb(c.banner_ink_2));
    tokens.set_banner_kicker(rgb(c.banner_kicker));
    tokens.set_banner_hover(rgb(c.banner_hover));
    tokens.set_close_hover(rgb(c.close_hover));
    tokens.set_close_hover_ink(rgb(c.close_hover_ink));
    tokens.set_action_tint(rgb(c.action_tint));
    tokens.set_window_ring(rgb(c.window_ring));
    tokens.set_paper_top(rgb(c.paper_top));
    tokens.set_paper_bottom(rgb(c.paper_bottom));
    tokens.set_window_border(rgb(c.window_border));
    tokens.set_gloss(rgba(c.gloss));
    tokens.set_shine(rgba(c.shine));
    tokens.set_selection(rgba(c.selection));
    tokens.set_selection_ring(rgba(c.selection_ring));
    tokens.set_selection_shine(rgba(c.selection_shine));
    tokens.set_selected_ink(rgb(c.selected_ink));
    tokens.set_selected_muted(rgb(c.selected_muted));
    tokens.set_segment_bg(rgb(c.segment_bg));
    tokens.set_segment_on(rgb(c.segment_on));
    tokens.set_keycap(rgb(c.keycap));
    tokens.set_keycap_ring(rgb(c.keycap_ring));
    tokens.set_tag(rgb(c.tag));
    tokens.set_tag_ink(rgb(c.tag_ink));
    tokens.set_tag_ring(rgb(c.tag_ring));
    tokens.set_footer_top(rgb(c.footer_top));
    tokens.set_footer_bottom(rgb(c.footer_bottom));
    tokens.set_tab_top(rgb(c.tab_top));
    tokens.set_tab_bottom(rgb(c.tab_bottom));
    tokens.set_glass(design.glass);
    tokens.set_motion_fast(i64::from(motion[0]));
    tokens.set_motion(i64::from(motion[1]));
    let shadow = rgb(c.shadow);
    tokens.set_shadow(slint::Color::from_argb_u8(
        46,
        shadow.red(),
        shadow.green(),
        shadow.blue(),
    ));
    tokens.set_dim(slint::Color::from_argb_u8(
        122,
        shadow.red(),
        shadow.green(),
        shadow.blue(),
    ));
    let (light, dark_colors) = (&design.light, &design.dark);
    tokens.set_preview_light_box(rgb(light.paper));
    tokens.set_preview_light_ink(rgb(light.ink));
    tokens.set_preview_light_line(rgb(light.border));
    tokens.set_preview_light_background(rgb(light.paper_2));
    tokens.set_preview_dark_box(rgb(dark_colors.paper));
    tokens.set_preview_dark_ink(rgb(dark_colors.ink));
    tokens.set_preview_dark_line(rgb(dark_colors.border));
    tokens.set_preview_dark_background(rgb(dark_colors.paper_2));

    let s = &design.shape;
    tokens.set_radius_control(s.radius_control);
    tokens.set_radius_card(s.radius_card);
    tokens.set_radius_tab(s.radius_tab);
    tokens.set_radius_window(s.radius_window);
    tokens.set_radius_art(s.radius_art);
    tokens.set_border_control(s.border_control);
    tokens.set_border_strong(s.border_strong);
    tokens.set_focus_width(s.focus_width);
    tokens.set_scrollbar_width(s.scrollbar_width);

    let t = &design.typography;
    tokens.set_ui_font(t.ui_font.into());
    tokens.set_mono_font(t.mono_font.into());
    tokens.set_size_search(t.size_search);
    tokens.set_size_history_input(t.size_history_input);
    tokens.set_size_title(t.size_title);
    tokens.set_size_banner(t.size_banner);
    tokens.set_size_result(t.size_result);
    tokens.set_size_tab(t.size_tab);
    tokens.set_size_label(t.size_label);
    tokens.set_size_check(t.size_check);
    tokens.set_size_body(t.size_body);
    tokens.set_size_button(t.size_button);
    tokens.set_size_desc(t.size_desc);
    tokens.set_size_path(t.size_path);
    tokens.set_size_meta(t.size_meta);
    tokens.set_size_kicker(t.size_kicker);
    tokens.set_size_key(t.size_key);
    tokens.set_size_hero(t.size_hero);
    tokens.set_size_question(t.size_question);
    tokens.set_size_badge(t.size_badge);
    tokens.set_weight_search(t.weight_search);
    tokens.set_weight_result(t.weight_result);

    match design.art {
        Art::Mascot => {
            tokens.set_app_icon(artwork.get_mascot_icon());
            tokens.set_art_search(artwork.get_mascot_search());
            tokens.set_art_clipboard(artwork.get_mascot_clipboard());
            tokens.set_art_banner(artwork.get_mascot_banner());
            tokens.set_art_welcome(artwork.get_mascot_welcome());
            tokens.set_art_done(artwork.get_mascot_done());
        }
    }
}

/// The design the user picked in Settings.
fn active_design() -> &'static Design {
    theme::design(with_app(|app| app.settings.general.design).id())
}

/// The animation durations the windows use now: the choice in Settings, and Windows' own
/// setting while the choice is automatic.
fn active_motion() -> [u32; 2] {
    with_app(|app| {
        theme::motion_ms(
            theme::design(app.settings.general.design.id()),
            app.settings.general.animations,
            app.system_animations,
        )
    })
}

/// Reads "Show animations in Windows" again; the next `apply_theme` uses it.
fn refresh_system_animations() {
    let on = tex_platform::system_animations();
    with_app(|app| app.system_animations = on);
}

/// Gives Settings the colors of each design in the current theme for its two thumbnails.
fn fill_design_previews(window: &SettingsWindow, dark: bool) {
    let preview = |design: &Design| {
        let c = theme::colors(design, dark);
        DesignPreview {
            top: rgb(c.paper_top),
            bottom: rgb(c.paper_bottom),
            tab_top: rgb(c.tab_top),
            tab_bottom: rgb(c.tab_bottom),
            border: rgb(c.window_border),
            selection: rgba(c.selection),
            ring: rgba(c.selection_ring),
            ink: rgb(c.ink),
            muted: rgb(c.muted),
            selected_ink: rgb(c.selected_ink),
        }
    };
    window.set_classic_preview(preview(theme::design(DesignChoice::Classic.id())));
    window.set_glass_preview(preview(theme::design(DesignChoice::Glass.id())));
}

/// Cuts the open popup windows again with the active design's radii.
fn reshape_windows(windows: &Windows) {
    if let Some(popup) = windows.popup.upgrade()
        && popup.window().is_visible()
    {
        shape_window(
            popup.window(),
            popup.get_tab_width(),
            popup.get_tab_height(),
        );
    }
    if let Some(history) = windows.history.upgrade()
        && history.window().is_visible()
    {
        shape_window(
            history.window(),
            history.get_tab_width(),
            history.get_tab_height(),
        );
    }
}

fn apply_theme(windows: &Windows) {
    let scheme = app::color_scheme(with_app(|app| {
        app.theme_preview.unwrap_or(app.settings.general.theme)
    }));
    let dark = scheme == ColorScheme::Dark;
    let design = active_design();
    let motion = active_motion();
    if let Some(popup) = windows.popup.upgrade() {
        popup.set_scheme(scheme);
        apply_design(
            &popup.global::<Tokens>(),
            &popup.global::<Artwork>(),
            design,
            dark,
            motion,
        );
    }
    if let Some(about) = windows.about.upgrade() {
        about.set_scheme(scheme);
        apply_design(
            &about.global::<Tokens>(),
            &about.global::<Artwork>(),
            design,
            dark,
            motion,
        );
    }
    if let Some(settings) = windows.settings.upgrade() {
        settings.set_scheme(scheme);
        apply_design(
            &settings.global::<Tokens>(),
            &settings.global::<Artwork>(),
            design,
            dark,
            motion,
        );
        fill_design_previews(&settings, dark);
    }
    if let Some(history) = windows.history.upgrade() {
        history.set_scheme(scheme);
        apply_design(
            &history.global::<Tokens>(),
            &history.global::<Artwork>(),
            design,
            dark,
            motion,
        );
    }
    if let Some(onboarding) = windows.onboarding.upgrade() {
        apply_design(
            &onboarding.global::<Tokens>(),
            &onboarding.global::<Artwork>(),
            design,
            dark,
            motion,
        );
    }
    reader_client::each(|reader| {
        reader.set_scheme(scheme);
        apply_design(
            &reader.global::<Tokens>(),
            &reader.global::<Artwork>(),
            design,
            dark,
            motion,
        );
    });
    editor_client::each(|editor| {
        apply_design(
            &editor.global::<Tokens>(),
            &editor.global::<Artwork>(),
            design,
            dark,
            motion,
        );
    });
}

fn apply_categories(popup: &Popup, settings: &Settings) {
    let search = &settings.search;
    popup.set_show_apps(search.show_apps);
    popup.set_show_files(search.show_files);
    popup.set_show_folders(search.show_folders);
    popup.set_enter_reveals(search.enter_action == EnterAction::Reveal);
    let hidden = match popup.get_filter() {
        1 => !search.show_apps,
        2 => !search.show_files,
        3 => !search.show_folders,
        _ => false,
    };
    if hidden {
        popup.set_filter(0);
    }
}

fn fill_settings(window: &SettingsWindow, app: &AppState) {
    window.set_hotkey_text(app.shortcut().display().into());
    window.set_hotkey_keys(keys_model(&app.shortcut()));
    window.set_hotkey_error(if app.hotkey_failed { 3 } else { 0 });
    window.set_recording(false);
    window.set_winkey_error(app.winkey_error.as_str().into());
    window.set_history_hotkey_text(app.history_shortcut().display().into());
    window.set_history_hotkey_keys(keys_model(&app.history_shortcut()));
    window.set_history_hotkey_error(if app.history_hotkey_failed { 3 } else { 0 });
    window.set_history_recording(false);
    window.set_capture_error(app.capture_error.as_str().into());
    fill_values(window, &app.settings);
    window.set_catalog_filter("".into());
    fill_catalog(window, &app.settings, hibernate_allowed());
}

/// Shows what `settings` holds, everything that does not depend on the running app.
fn fill_values(window: &SettingsWindow, settings: &Settings) {
    let general = &settings.general;
    let search = &settings.search;
    window
        .global::<Markup>()
        .on_parse(|text| reader_client::styled(&text));
    window.set_language(match general.language {
        Language::System => 0,
        Language::PtBr => 1,
        Language::En => 2,
    });
    window.set_theme(match general.theme {
        Theme::System => 0,
        Theme::Light => 1,
        Theme::Dark => 2,
    });
    window.set_design(match general.design {
        DesignChoice::Classic => 0,
        DesignChoice::Glass => 1,
    });
    window.set_animations(match general.animations {
        Animations::Auto => 0,
        Animations::On => 1,
        Animations::Off => 2,
    });
    window.set_windows_key(general.windows_key);
    window.set_capture_shortcut(general.capture_shortcut);
    window.set_start_with_windows(general.start_with_windows);
    window.set_auto_update(general.auto_update);
    window.set_remote_images(general.remote_images);
    window.set_copy_hud(general.copy_hud);
    window.set_popup_monitor(match general.popup_monitor {
        PopupMonitor::Cursor => 0,
        PopupMonitor::Primary => 1,
    });
    window.set_keep_search(match search.keep_last_search {
        KeepSearch::Never => 0,
        KeepSearch::Seconds30 => 1,
        KeepSearch::Minute1 => 2,
        KeepSearch::Minutes5 => 3,
        KeepSearch::Always => 4,
    });
    window.set_include_hidden(search.include_hidden);
    window.set_calculator(search.calculator);
    window.set_suggestions(search.suggestions);
    window.set_window_commands(search.window_commands);
    window.set_system_commands(search.system_commands);
    window.set_capture_commands(search.capture_commands);
    window.set_include_system(search.include_system);
    window.set_show_apps(search.show_apps);
    window.set_show_files(search.show_files);
    window.set_show_folders(search.show_folders);
    window.set_enter_action(match search.enter_action {
        EnterAction::Open => 0,
        EnterAction::Reveal => 1,
    });
    window.set_selected_excluded(-1);
    fill_folders(window, settings);
    let clipboard = &settings.clipboard;
    window.set_paused(clipboard.paused);
    window.set_capture_text(clipboard.capture_text);
    window.set_capture_images(clipboard.capture_images);
    window.set_item_size(preset_index(&ITEM_SIZES_MB, clipboard.max_item_mb));
    window.set_on_pick(match clipboard.on_pick {
        OnPick::Copy => 0,
        OnPick::CopyAndPaste => 1,
    });
    window.set_cleanup(match clipboard.cleanup {
        Cleanup::Time => 0,
        Cleanup::Storage => 1,
    });
    window.set_cleanup_days(preset_index(&CLEANUP_DAYS, clipboard.cleanup_days));
    window.set_cleanup_limit(preset_index(&STORAGE_LIMITS_MB, clipboard.cleanup_limit_mb));
    window.set_respect_exclusion(clipboard.respect_exclusion);
    window.set_selected_ignored(-1);
    fill_ignored_apps(window, settings);
    window.set_confirm_clear(false);
    window.set_editing_mask(-1);
    window.set_new_name("".into());
    window.set_new_pattern("".into());
    fill_masks(window, settings);
    let generate = &settings.generate;
    window.set_gen_formatted(generate.formatted);
    window.set_password_length(preset_index(&PASSWORD_LENGTHS, generate.password_length));
    window.set_password_symbols(generate.password_symbols);
    window.set_editing_generator(-1);
    window.set_gen_edit_name("".into());
    window.set_gen_edit_pattern("".into());
    window.set_gen_new_name("".into());
    window.set_gen_new_pattern("".into());
    fill_generators(window, settings);
}

/// Lists the commands that fit the filter of Settings › Commands, the groups turned off included.
fn fill_catalog(window: &SettingsWindow, settings: &Settings, hibernate: bool) {
    let english = english(settings);
    let groups: Vec<CatalogGroup> =
        catalog::list(&window.get_catalog_filter(), Available::all(hibernate))
            .into_iter()
            .map(|(group, commands)| {
                let rows: Vec<CatalogRow> = commands
                    .into_iter()
                    .map(|(command, _)| catalog_row(command, english))
                    .collect();
                CatalogGroup {
                    group: group.index(),
                    rows: ModelRc::new(VecModel::from(rows)),
                }
            })
            .collect();
    window.set_catalog(ModelRc::new(VecModel::from(groups)));
}

fn catalog_row(command: catalog::Command, english: bool) -> CatalogRow {
    let (fx, fy, fw, fh) = match command {
        catalog::Command::Window(command) => window_cmd::fractions(command),
        _ => (0.0, 0.0, 0.0, 0.0),
    };
    CatalogRow {
        title: command.title(english).into(),
        hint: command.hint(english).into(),
        also: also_text(command.synonyms(english)).into(),
        confirms: command.confirms(),
        command: command.index(),
        fx,
        fy,
        fw,
        fh,
    }
}

/// The first synonyms of a command, which are the most common ones.
fn also_text(synonyms: &[&str]) -> String {
    const SHOWN: usize = 5;
    synonyms[..synonyms.len().min(SHOWN)].join(", ")
}

fn preset_index(presets: &[u32], value: u32) -> i32 {
    presets
        .iter()
        .position(|preset| *preset == value)
        .map_or(0, |index| index as i32)
}

fn preset_at(presets: &[u32], index: i32, current: u32) -> u32 {
    usize::try_from(index)
        .ok()
        .and_then(|index| presets.get(index).copied())
        .unwrap_or(current)
}

fn fill_ignored_apps(window: &SettingsWindow, settings: &Settings) {
    let items: Vec<StandardListViewItem> = settings
        .clipboard
        .ignored_apps
        .iter()
        .map(|app| StandardListViewItem::from(app.as_str()))
        .collect();
    window.set_ignored_apps(ModelRc::new(VecModel::from(items)));
}

fn fill_folders(window: &SettingsWindow, settings: &Settings) {
    let items: Vec<StandardListViewItem> = settings
        .search
        .excluded_folders
        .iter()
        .map(|folder| StandardListViewItem::from(folder.as_str()))
        .collect();
    window.set_excluded(ModelRc::new(VecModel::from(items)));
}

/// The settings shown in the window, on top of `current` for what the window does not edit.
fn read_settings(window: &SettingsWindow, current: &Settings) -> Settings {
    let mut settings = current.clone();
    let general = &mut settings.general;
    general.language = match window.get_language() {
        1 => Language::PtBr,
        2 => Language::En,
        _ => Language::System,
    };
    general.theme = match window.get_theme() {
        1 => Theme::Light,
        2 => Theme::Dark,
        _ => Theme::System,
    };
    general.design = match window.get_design() {
        1 => DesignChoice::Glass,
        _ => DesignChoice::Classic,
    };
    general.animations = match window.get_animations() {
        1 => Animations::On,
        2 => Animations::Off,
        _ => Animations::Auto,
    };
    general.windows_key = window.get_windows_key();
    general.capture_shortcut = window.get_capture_shortcut();
    general.start_with_windows = window.get_start_with_windows();
    general.auto_update = window.get_auto_update();
    general.remote_images = window.get_remote_images();
    general.copy_hud = window.get_copy_hud();
    general.popup_monitor = match window.get_popup_monitor() {
        1 => PopupMonitor::Primary,
        _ => PopupMonitor::Cursor,
    };
    let search = &mut settings.search;
    search.keep_last_search = match window.get_keep_search() {
        0 => KeepSearch::Never,
        1 => KeepSearch::Seconds30,
        3 => KeepSearch::Minutes5,
        4 => KeepSearch::Always,
        _ => KeepSearch::Minute1,
    };
    search.include_hidden = window.get_include_hidden();
    search.calculator = window.get_calculator();
    search.suggestions = window.get_suggestions();
    search.window_commands = window.get_window_commands();
    search.system_commands = window.get_system_commands();
    search.capture_commands = window.get_capture_commands();
    search.include_system = window.get_include_system();
    search.show_apps = window.get_show_apps();
    search.show_files = window.get_show_files();
    search.show_folders = window.get_show_folders();
    search.enter_action = match window.get_enter_action() {
        1 => EnterAction::Reveal,
        _ => EnterAction::Open,
    };
    let clipboard = &mut settings.clipboard;
    clipboard.paused = window.get_paused();
    clipboard.capture_text = window.get_capture_text();
    clipboard.capture_images = window.get_capture_images();
    clipboard.max_item_mb = preset_at(
        &ITEM_SIZES_MB,
        window.get_item_size(),
        clipboard.max_item_mb,
    );
    clipboard.on_pick = match window.get_on_pick() {
        1 => OnPick::CopyAndPaste,
        _ => OnPick::Copy,
    };
    clipboard.cleanup = match window.get_cleanup() {
        1 => Cleanup::Storage,
        _ => Cleanup::Time,
    };
    clipboard.cleanup_days = preset_at(
        &CLEANUP_DAYS,
        window.get_cleanup_days(),
        clipboard.cleanup_days,
    );
    clipboard.cleanup_limit_mb = preset_at(
        &STORAGE_LIMITS_MB,
        window.get_cleanup_limit(),
        clipboard.cleanup_limit_mb,
    );
    clipboard.respect_exclusion = window.get_respect_exclusion();
    let generate = &mut settings.generate;
    generate.formatted = window.get_gen_formatted();
    generate.password_length = preset_at(
        &PASSWORD_LENGTHS,
        window.get_password_length(),
        generate.password_length,
    );
    generate.password_symbols = window.get_password_symbols();
    settings.normalize();
    settings
}

/// Shows the settings window, on `tab` when given.
fn show_settings(windows: &Windows, client: &SearchClient, tab: Option<i32>) {
    let Some(window) = windows.settings.upgrade() else {
        return;
    };
    refresh_system_animations();
    apply_theme(windows);
    with_app(|app| fill_settings(&window, app));
    show_update_status(windows, &with_updates(|updates| updates.status.clone()));
    window.set_history_unavailable(with_history(|history| history.unavailable.clone()).into());
    if let Some(tab) = tab {
        window.set_current_tab(tab);
    }
    if window.get_current_tab() == SEARCH_TAB {
        client.send(Command::Status);
    }
    send_history(ClipboardCommand::Usage);
    let _ = window.show();
    window.invoke_take_focus();
    if let Some(hwnd) = window_hwnd(window.window()) {
        round_corners(hwnd);
    }
    window
        .window()
        .with_winit_window(|window| window.focus_window());
}

/// Opens the onboarding centered on the primary monitor, with the current settings selected.
fn start_onboarding(windows: &Windows, upgrade: bool) {
    let onboarding = with_app(|app| Onboarding::new(&app.settings, upgrade));
    ONBOARDING.with_borrow_mut(|state| *state = Some(onboarding));
    let Some(window) = windows.onboarding.upgrade() else {
        return;
    };
    refresh_onboarding(windows);
    apply_theme(windows);
    if let Some(area) = primary_work_area() {
        let (x, y) = placement::centered_origin(
            &area,
            placement::ONBOARDING_WIDTH,
            placement::ONBOARDING_HEIGHT,
        );
        window.window().set_position(PhysicalPosition::new(x, y));
    }
    let _ = window.show();
    if let Some(hwnd) = window_hwnd(window.window()) {
        round_corners(hwnd);
    }
    window
        .window()
        .with_winit_window(|window| window.focus_window());
}

/// Hides the settings window and opens the onboarding again with the current settings
/// selected, or focuses it when it is already open. `onboarding_done` stays true meanwhile.
fn redo_onboarding(windows: &Windows) {
    if let Some(window) = windows.settings.upgrade() {
        window
            .window()
            .dispatch_event(slint::platform::WindowEvent::CloseRequested);
    }
    if ONBOARDING.with_borrow(Option::is_none) {
        start_onboarding(windows, true);
    } else if let Some(window) = windows.onboarding.upgrade() {
        window
            .window()
            .with_winit_window(|window| window.focus_window());
    }
}

fn refresh_onboarding(windows: &Windows) {
    let (Some(window), Some(onboarding)) = (
        windows.onboarding.upgrade(),
        ONBOARDING.with_borrow(|onboarding| onboarding.clone()),
    ) else {
        return;
    };
    let (shortcut, history, windows_key) = with_app(|app| {
        (
            app.shortcut(),
            app.history_shortcut(),
            app.settings.general.windows_key,
        )
    });
    window.set_step(onboarding.step as i32);
    window.set_selected(onboarding.selected());
    window.set_upgrade(onboarding.upgrade);
    window.set_progress(onboarding.progress());
    window.set_hotkey_text(shortcut.display().into());
    window.set_hotkey_keys(keys_model(&shortcut));
    window.set_history_hotkey_text(history.display().into());
    window.set_done_win(windows_key);
}

/// Answers the current question; the theme question previews its answer at once.
fn onboarding_select(windows: &Windows, option: i32) {
    let Ok(option) = usize::try_from(option) else {
        return;
    };
    let saved = with_app(|app| app.settings.general.theme);
    let preview =
        with_onboarding(|onboarding| onboarding.select(option).then(|| onboarding.theme(saved)))
            .flatten();
    if let Some(theme) = preview {
        with_app(|app| app.theme_preview = Some(theme));
        apply_theme(windows);
    }
    refresh_onboarding(windows);
}

/// Moves forward; leaving the theme question with the default shown previews it.
fn onboarding_next(windows: &Windows, client: &SearchClient) {
    let saved = with_app(|app| app.settings.general.theme);
    let moved = with_onboarding(|onboarding| {
        let before = onboarding.theme(saved);
        let outcome = onboarding.next();
        let after = onboarding.theme(saved);
        (outcome, (after != before).then_some(after))
    });
    if let Some((_, Some(theme))) = moved {
        with_app(|app| app.theme_preview = Some(theme));
        apply_theme(windows);
    }
    match moved.map(|(outcome, _)| outcome) {
        Some(Outcome::Concluded) => conclude_onboarding(windows, client),
        Some(Outcome::OpenSearch) => {
            ONBOARDING.with_borrow_mut(|onboarding| *onboarding = None);
            if let Some(window) = windows.onboarding.upgrade() {
                let _ = window.hide();
            }
            show_popup(windows, client);
            return;
        }
        Some(Outcome::Moved) | None => {}
    }
    refresh_onboarding(windows);
}

/// Writes the answers over the current settings, marks the onboarding done and applies it
/// all through the same path the settings window uses.
fn conclude_onboarding(windows: &Windows, client: &SearchClient) {
    let Some(onboarding) = ONBOARDING.with_borrow(|onboarding| onboarding.clone()) else {
        return;
    };
    let old = with_app(|app| {
        app.theme_preview = None;
        app.settings.clone()
    });
    let mut new = old.clone();
    onboarding.apply(&mut new);
    apply_settings(windows, client, &old, new);
    apply_theme(windows);
    if let Some(window) = windows.settings.upgrade()
        && window.window().is_visible()
    {
        with_app(|app| fill_settings(&window, app));
    }
}

fn wire_onboarding(window: &OnboardingWindow, windows: &Windows, client: &SearchClient) {
    window.on_drag({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                window.window().with_winit_window(|window| {
                    let _ = window.drag_window();
                });
            }
        }
    });
    window.on_select({
        let windows = windows.clone();
        move |option| onboarding_select(&windows, option)
    });
    window.on_next({
        let windows = windows.clone();
        let client = client.clone();
        move || onboarding_next(&windows, &client)
    });
    window.on_back({
        let windows = windows.clone();
        move || {
            with_onboarding(Onboarding::back);
            refresh_onboarding(&windows);
        }
    });
    window.on_skip({
        let windows = windows.clone();
        let client = client.clone();
        move || {
            if with_onboarding(Onboarding::skip) == Some(true) {
                conclude_onboarding(&windows, &client);
            }
            refresh_onboarding(&windows);
        }
    });
    window.on_close_window({
        let weak = window.as_weak();
        move || {
            if let Some(window) = weak.upgrade() {
                window
                    .window()
                    .dispatch_event(slint::platform::WindowEvent::CloseRequested);
            }
        }
    });
    window.window().on_close_requested({
        let windows = windows.clone();
        let client = client.clone();
        move || {
            if with_onboarding(Onboarding::skip) == Some(true) {
                conclude_onboarding(&windows, &client);
            }
            ONBOARDING.with_borrow_mut(|onboarding| *onboarding = None);
            CloseRequestResponse::HideWindow
        }
    });
}

fn toggle_popup(windows: &Windows, client: &SearchClient) {
    let Some(popup) = windows.popup.upgrade() else {
        return;
    };
    if popup.window().is_visible() {
        close_popup(&popup);
    } else {
        show_popup(windows, client);
    }
}

fn tray_toggle(windows: &Windows, client: &SearchClient) {
    let Some(popup) = windows.popup.upgrade() else {
        return;
    };
    if popup.window().is_visible() {
        close_popup(&popup);
    } else if !with_app(|app| app::tray_click_closes(app.closed_at, Instant::now())) {
        show_popup(windows, client);
    }
}

fn is_foreground(popup: &Popup) -> bool {
    popup_hwnd(popup) == Some(foreground_window())
}

fn window_hwnd(window: &slint::Window) -> Option<isize> {
    window
        .with_winit_window(
            |window| match window.window_handle().map(|handle| handle.as_raw()) {
                Ok(RawWindowHandle::Win32(handle)) => Some(handle.hwnd.get()),
                _ => None,
            },
        )
        .flatten()
}

fn popup_hwnd(popup: &Popup) -> Option<isize> {
    window_hwnd(popup.window())
}

/// The window that was in front before the popup or the history, when one of them has the focus:
/// a capture started over them gives the foreground back there, not to them.
fn tex_window_behind() -> Option<isize> {
    let (windows, _) = REOPEN.with_borrow(Clone::clone)?;
    let front = foreground_window();
    if let Some(popup) = windows.popup.upgrade()
        && popup_hwnd(&popup) == Some(front)
    {
        return Some(with_app(|app| app.previous_foreground));
    }
    let history = windows.history.upgrade()?;
    (window_hwnd(history.window()) == Some(front)).then(|| with_app(|app| app.paste_target))
}

/// Clips a popup window to its "tex -" tab and body.
fn shape_window(window: &slint::Window, tab_width: f32, tab_height: f32) {
    let Some(hwnd) = window_hwnd(window) else {
        return;
    };
    let scale = window.scale_factor();
    let size = window.size();
    let (tab_radius, body_radius) = active_design().cut_radii();
    shape_tabbed_window(
        hwnd,
        size.width as i32,
        size.height as i32,
        placement::physical(tab_width, scale),
        placement::physical(tab_height, scale),
        placement::physical(tab_radius, scale),
        placement::physical(body_radius, scale),
    );
}

/// The only way the popup closes, so the time it closed is always known.
fn hide_popup(popup: &Popup) {
    if popup.window().is_visible() {
        with_app(|app| app.closed_at = Some(Instant::now()));
    }
    leave_mask(popup);
    disarm(popup);
    popup.invoke_close_panel();
    lock_foreground(false);
    let _ = popup.hide();
}

/// Closes the popup from the keyboard or a toggle, giving the foreground back to the window
/// that had it instead of letting Windows pick the next one. Hiding because the focus went
/// elsewhere uses [`hide_popup`], so the window the user chose keeps it.
fn close_popup(popup: &Popup) {
    let previous = with_app(|app| std::mem::take(&mut app.previous_foreground));
    if popup.window().is_visible() && is_foreground(popup) {
        lock_foreground(false);
        restore_foreground(previous);
    }
    hide_popup(popup);
}

/// Restores the last search if it is recent enough (otherwise clears it), asks the service
/// for its status, moves the popup to the configured monitor and gives it keyboard focus.
/// The popup only closes when it loses the focus, so one that cannot get it is hidden again.
fn show_popup(windows: &Windows, client: &SearchClient) {
    let Some(popup) = windows.popup.upgrade() else {
        return;
    };
    let seed = with_app(|app| app.mask_seed.take());
    refresh_system_animations();
    apply_theme(windows);
    let (keep, monitor) = with_app(|app| {
        let keep = std::mem::take(&mut app.reopen_keeps)
            || app.closed_at.is_some_and(|closed_at| {
                app.settings
                    .search
                    .keep_last_search
                    .keeps(closed_at, Instant::now())
            });
        (keep, app.settings.general.popup_monitor)
    });
    let keep = keep && seed.is_none() && !full_query(&popup).trim().is_empty();
    if !keep {
        popup.invoke_reset();
        popup.set_rows(ModelRc::default());
        set_tab_counts(&popup, None);
        popup.set_selected(-1);
        popup.set_has_answer(false);
        popup.set_answer_selected(false);
        popup.set_browsing(false);
        leave_mask(&popup);
    }
    META.with_borrow_mut(MetaCache::clear);
    if keep {
        request_visible_meta(&popup);
    } else {
        show_home(&popup);
    }
    popup.set_status_indexing("".into());
    popup.set_status_failed("".into());
    popup.set_status_ready_letters("".into());
    popup.set_service_unavailable(false);
    client.send(Command::Status);
    store().refresh_if_stale();
    check_updates_if_stale(windows);
    let area = match monitor {
        PopupMonitor::Cursor => work_area_under_cursor(),
        PopupMonitor::Primary => primary_work_area(),
    };
    with_app(|app| app.hud_area = area);
    hud::hide();
    if let Some(area) = area {
        let (x, y) = placement::popup_origin(&area, placement::POPUP_WIDTH);
        popup.window().set_position(PhysicalPosition::new(x, y));
    }
    let previous = if seed.is_some() {
        with_app(|app| app.paste_target)
    } else {
        foreground_window()
    };
    let target = window_info(previous);
    popup.set_window_title(
        target
            .as_ref()
            .map(|info| window_cmd::cut_title(&info.title))
            .unwrap_or_default()
            .into(),
    );
    with_app(|app| {
        app.previous_foreground = previous;
        app.window_target = target.map(|info| (previous, info));
        app.hibernate = hibernate_allowed();
    });
    popup.set_entering(true);
    if popup.show().is_err() {
        return;
    }
    let _ = popup.get_enter_alpha();
    popup.set_entering(false);
    popup
        .window()
        .with_winit_window(|window| window.set_skip_taskbar(true));
    shape_window(
        popup.window(),
        popup.get_tab_width(),
        popup.get_tab_height(),
    );
    let Some(window) = popup_hwnd(&popup).filter(|window| take_foreground(*window)) else {
        hide_popup(&popup);
        return;
    };
    {
        let windows = windows.clone();
        catch_windows_key(window, move || {
            if !with_app(|app| app.settings.winkey_active()) {
                return false;
            }
            let windows = windows.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(popup) = windows.popup.upgrade() {
                    close_popup(&popup);
                }
            });
            true
        });
    }
    lock_foreground(true);
    if let Some(text) = seed {
        open_mask_seed(&popup, client, text);
    } else if keep {
        popup.invoke_restore();
        search(&popup, client);
    }
}

/// Whether the interface is in English, which picks the English command words and generator names.
fn english(settings: &Settings) -> bool {
    matches!(
        app::calc_locale(settings.general.language),
        tex_calc::Locale::En
    )
}

/// Opens the command panel on the history item the Ctrl+M shortcut picked: the query that fits it,
/// with the item as the first clip. The clipboard's recent texts follow when the worker answers.
fn open_mask_seed(popup: &Popup, client: &SearchClient, text: String) {
    let query = with_app(|app| {
        mask_cmd::history_query(
            &app.settings.compiled_masks(),
            &text,
            english(&app.settings),
        )
    });
    with_app(|app| {
        app.mask_clips = vec![text.clone()];
        app.mask_chosen = 0;
        app.mask_seed_text = Some(text);
    });
    set_full_query(popup, &query);
    search(popup, client);
    popup.invoke_cursor_to(popup.get_query().len() as i32);
}

/// The query as the commands read it: the command chip, a space and the search field's text.
fn full_query(popup: &Popup) -> String {
    let chip = popup.get_command_chip();
    if chip.is_empty() {
        popup.get_query().to_string()
    } else {
        format!("{chip} {}", popup.get_query())
    }
}

/// Puts `query` in the search field, taking its command word out as the chip.
fn set_full_query(popup: &Popup, query: &str) {
    match mask_cmd::split_chip(query) {
        Some((word, rest)) => {
            set_chip(popup, word);
            popup.set_query(rest.into());
        }
        None => {
            popup.set_command_chip("".into());
            popup.set_query(query.into());
        }
    }
}

/// Whether `query` starts with the word of a text command but asks for a system one.
fn is_system_phrase(query: &str) -> bool {
    with_app(|app| app.settings.search.system_commands) && sys_cmd::claims(query)
}

fn set_chip(popup: &Popup, word: &str) {
    let kind = match mask_cmd::command_kind(word) {
        Some(mask_cmd::Kind::Clean) | None => 0,
        Some(mask_cmd::Kind::Format) => 1,
        Some(mask_cmd::Kind::Generate) => 2,
    };
    popup.set_chip_kind(kind);
    popup.set_command_chip(word.into());
}

/// After an edit of the search field: a command word followed by a space becomes the chip, keeping
/// the cursor where it was in the text that stays; with a chip, spaces at the start of the field
/// are dropped, so the chip's word and the text stay apart. A query that names a system command,
/// such as "limpar lixeira", has no chip: its word goes back to the field.
fn settle_chip(popup: &Popup) {
    let text = popup.get_query();
    let cursor = usize::try_from(popup.get_field_cursor()).unwrap_or(0);
    let query = full_query(popup);
    if is_system_phrase(&query) {
        let chip = popup.get_command_chip();
        if !chip.is_empty() {
            popup.set_command_chip("".into());
            popup.set_query(query.into());
            popup.invoke_cursor_to((chip.len() + 1 + cursor) as i32);
        }
        return;
    }
    if popup.get_command_chip().is_empty() {
        let Some((word, rest)) = mask_cmd::split_chip(&text) else {
            return;
        };
        let cursor = cursor
            .saturating_sub(text.len() - rest.len())
            .min(rest.len());
        set_chip(popup, word);
        popup.set_query(rest.into());
        popup.invoke_cursor_to(cursor as i32);
    } else {
        let rest = text.trim_start();
        if rest.len() != text.len() {
            let cursor = cursor.saturating_sub(text.len() - rest.len());
            popup.set_query(rest.into());
            popup.invoke_cursor_to(cursor as i32);
        }
    }
}

/// Backspace at the start of the field with a chip: the word comes back as text, without the
/// space, and the cursor goes to its end.
fn remove_chip(popup: &Popup) {
    let word = popup.get_command_chip();
    let text = format!("{word}{}", popup.get_query());
    popup.set_command_chip("".into());
    popup.set_query(text.into());
    popup.invoke_cursor_to(word.len() as i32);
}

/// Shows the calculator's card for the current query, selecting it, or hides it and gives the
/// selection back to the first result when the card was selected. The rows are still the ones of
/// the query before, so none of their commands is selected.
fn calculate(popup: &Popup) {
    let (enabled, language) = with_app(|app| {
        (
            app.settings.search.calculator,
            app.settings.general.language,
        )
    });
    let context = tex_calc::Context::now(app::calc_locale(language));
    let answer = if enabled && popup.get_filter() == 0 {
        tex_calc::evaluate(&full_query(popup), &context)
    } else {
        None
    };
    let Some(answer) = answer else {
        let was_selected = popup.get_answer_selected();
        popup.set_has_answer(false);
        popup.set_answer_selected(false);
        if was_selected {
            let rows = popup.get_rows();
            let is_item: Vec<bool> = rows
                .iter()
                .map(|row| !row.header && !is_command(&row))
                .collect();
            popup.set_selected(step_selection(&is_item, None, 1).map_or(-1, |index| index as i32));
        }
        return;
    };
    let (kind, place, weekday, offset_minutes) = match answer.kind {
        tex_calc::AnswerKind::Number => (0, String::new(), 0, 0),
        tex_calc::AnswerKind::Quantity => (1, String::new(), 0, 0),
        tex_calc::AnswerKind::Duration => (2, String::new(), 0, 0),
        tex_calc::AnswerKind::Date { weekday } => (3, String::new(), i32::from(weekday), 0),
        tex_calc::AnswerKind::Time {
            place,
            weekday,
            offset_minutes,
        } => (4, place, i32::from(weekday), offset_minutes),
    };
    popup.set_answer(CalcAnswer {
        expression: answer.expression.into(),
        result: answer.result.into(),
        copy: answer.copy.into(),
        kind,
        place: place.into(),
        weekday,
        offset_minutes,
    });
    popup.set_has_answer(true);
    popup.set_answer_selected(true);
    popup.set_selected(-1);
}

fn search(popup: &Popup, client: &SearchClient) {
    let query = full_query(popup);
    popup.set_expanded(!query.trim().is_empty());
    popup.set_empty_query(window_cmd::cut_title(query.trim()).into());
    popup.set_home(false);
    let browse = browse_term(&query).filter(|_| popup.get_filter() == 0);
    popup.set_browsing(browse.is_some());
    if let Some(term) = browse {
        show_commands(popup, term);
        return;
    }
    let command =
        mask_cmd::parse(&query).filter(|_| popup.get_filter() == 0 && !is_system_phrase(&query));
    if let Some(command) = command {
        set_tab_counts(popup, None);
        mask_panel(popup, &command);
        return;
    }
    leave_mask(popup);
    calculate(popup);
    if query.trim().is_empty() {
        set_tab_counts(popup, None);
        show_home(popup);
        return;
    }
    popup.set_searching(true);
    client.search(
        query.to_string(),
        current_filter(popup),
        with_app(|app| app::search_options(&app.settings.search)),
    );
}

/// The list of commands a query that starts with `>` asks for. It needs no search: the answer of
/// an earlier one is ignored while `browsing` holds.
fn show_commands(popup: &Popup, term: &str) {
    set_tab_counts(popup, None);
    leave_mask(popup);
    popup.set_has_answer(false);
    popup.set_answer_selected(false);
    let available = available_commands(Filter::All);
    let rows = browse_rows(term, with_app(|app| english(&app.settings)), available);
    ensure_bin(popup, &rows);
    let selected = initial_selection(&rows).map_or(-1, |index| index as i32);
    popup.set_rows(result_model(&rows));
    popup.set_selected(selected);
    popup.set_searching(false);
}

/// Shows the results of each category on the tabs, or hides the numbers.
fn set_tab_counts(popup: &Popup, totals: Option<Totals>) {
    let number =
        |count: Option<u32>| count.map_or(-1, |count| i32::try_from(count).unwrap_or(i32::MAX));
    popup.set_apps_count(number(totals.map(|totals| totals.apps)));
    popup.set_folders_count(number(totals.map(|totals| totals.folders)));
    popup.set_files_count(number(totals.map(|totals| totals.files)));
}

/// The popup with no query: the favorites, then the most used apps (when suggestions are on).
/// It expands only when there is something to show.
fn show_home(popup: &Popup) {
    let filter = current_filter(popup);
    let store_apps = store().apps();
    let rows = with_app(|app| {
        let shown = app.shown();
        let favorites = app.favorites.visible(filter, shown);
        let suggest = app.settings.search.suggestions
            && shown.apps
            && matches!(filter, Filter::All | Filter::Apps);
        let suggestions: Vec<&str> = if suggest {
            app.usage.top(SUGGESTIONS, usage::now(), |path| {
                app.favorites.contains(path)
                    || (store::is_store_path(path)
                        && store::display_name(&store_apps, path).is_none())
            })
        } else {
            Vec::new()
        };
        home_rows(&favorites, &suggestions, &store_apps)
    });
    popup.set_expanded(!rows.is_empty());
    popup.set_home(!rows.is_empty());
    let model = result_model(&rows);
    for (index, suggested) in suggested_flags(&rows).into_iter().enumerate() {
        if let Some(mut row) = model.row_data(index)
            && suggested
        {
            row.suggested = true;
            model.set_row_data(index, row);
        }
    }
    popup.set_rows(model);
    let is_item: Vec<bool> = rows.iter().map(Row::is_item).collect();
    popup.set_selected(step_selection(&is_item, None, 1).map_or(-1, |index| index as i32));
}

/// The popup's rows for `rows`, with their icons asked for and their favorite flags set.
fn result_model(rows: &[Row]) -> ModelRc<ResultRow> {
    let viewer_exts = reader_client::viewer_extensions();
    let mut model: Vec<ResultRow> = rows
        .iter()
        .zip(header_counts(rows))
        .map(|(row, count)| to_result_row(row, count, &viewer_exts))
        .collect();
    let now = now_ms();
    let (generation, wanted) = META.with_borrow_mut(|cache| {
        for row in model.iter_mut().filter(|row| row_wants_meta(row)) {
            if let Some(Some(modified)) = cache.get(&row.path) {
                (row.age_kind, row.age_value) = age(now, modified, local_time);
            }
        }
        let paths = model
            .iter()
            .filter(|row| row_wants_meta(row))
            .map(|row| row.path.as_str());
        (cache.generation(), cache.wanted(paths))
    });
    request_meta(generation, wanted);
    ModelRc::new(VecModel::from(model))
}

fn row_wants_meta(row: &ResultRow) -> bool {
    !row.header && wants_meta(&row.path, row.is_app)
}

fn request_meta(generation: u64, paths: Vec<String>) {
    if !paths.is_empty()
        && let Some(loader) = META_LOADER.get()
    {
        loader.request(generation, paths);
    }
}

/// Asks for the dates of the rows already on screen that have none yet.
fn request_visible_meta(popup: &Popup) {
    let rows = popup.get_rows();
    let paths: Vec<String> = (0..rows.row_count())
        .filter_map(|index| rows.row_data(index))
        .filter(row_wants_meta)
        .map(|row| row.path.to_string())
        .collect();
    let (generation, wanted) = META.with_borrow_mut(|cache| {
        (
            cache.generation(),
            cache.wanted(paths.iter().map(String::as_str)),
        )
    });
    request_meta(generation, wanted);
}

/// Stores the dates read for the current popup opening and puts them on the visible rows,
/// leaving the rest of the list as it is.
fn meta_loaded(popup: &Popup, generation: u64, answers: Vec<(String, Option<i64>)>) {
    let now = now_ms();
    let kept: Vec<(String, i64)> = META.with_borrow_mut(|cache| {
        answers
            .into_iter()
            .filter_map(|(path, modified)| {
                cache
                    .insert(generation, path.clone(), modified)
                    .then_some(modified.map(|modified| (path, modified)))
                    .flatten()
            })
            .collect()
    });
    if kept.is_empty() {
        return;
    }
    let rows = popup.get_rows();
    for index in 0..rows.row_count() {
        let Some(mut row) = rows.row_data(index).filter(row_wants_meta) else {
            continue;
        };
        if let Some((_, modified)) = kept.iter().find(|(path, _)| *path == row.path.as_str()) {
            (row.age_kind, row.age_value) = age(now, *modified, local_time);
            rows.set_row_data(index, row);
        }
    }
}

/// Ctrl+D or the star on a row: adds the row to the favorites or removes it. With no query the home
/// list is built again, keeping the selection on the row or near its place; otherwise only the row's star changes.
fn toggle_favorite(popup: &Popup, index: i32) {
    if popup.get_mask_mode() {
        return;
    }
    let Some(index) = usize::try_from(index).ok() else {
        return;
    };
    let rows = popup.get_rows();
    let Some(mut row) = rows
        .row_data(index)
        .filter(|row| !row.header && !is_command(row))
    else {
        return;
    };
    let favorite = Favorite {
        path: row.path.to_string(),
        name: row.title.to_string(),
        is_dir: row.is_dir,
        is_app: row.is_app,
    };
    let now_favorite = with_app(|app| {
        let now_favorite = app.favorites.toggle(favorite);
        app.save_favorites();
        now_favorite
    });
    if !full_query(popup).trim().is_empty() {
        row.favorite = now_favorite;
        rows.set_row_data(index, row);
        return;
    }
    show_home(popup);
    let rows = popup.get_rows();
    let moved = (0..rows.row_count()).find(|&i| {
        rows.row_data(i)
            .is_some_and(|other| !other.header && other.path == row.path)
    });
    let is_item: Vec<bool> = rows.iter().map(|row| !row.header).collect();
    let selected = moved.or_else(|| nearest_item(&is_item, index));
    popup.set_selected(selected.map_or(-1, |index| index as i32));
}

/// The X button or Delete on a suggested app: the app stays out of the suggestions until the usage
/// history is cleared. The selection goes to the nearest item.
fn remove_suggestion(popup: &Popup, index: i32) {
    if popup.get_mask_mode() {
        return;
    }
    let Some(index) = usize::try_from(index).ok() else {
        return;
    };
    let rows = popup.get_rows();
    let Some(row) = rows
        .row_data(index)
        .filter(|row| !row.header && row.suggested)
    else {
        return;
    };
    with_app(|app| {
        app.usage.hide(row.path.as_str());
        app.save_usage();
    });
    show_home(popup);
    let rows = popup.get_rows();
    let is_item: Vec<bool> = rows.iter().map(|row| !row.header).collect();
    let selected = nearest_item(&is_item, index);
    popup.set_selected(selected.map_or(-1, |index| index as i32));
}

fn current_filter(popup: &Popup) -> Filter {
    match popup.get_filter() {
        1 => Filter::Apps,
        2 => Filter::Files,
        3 => Filter::Folders,
        _ => Filter::All,
    }
}

fn move_selection(popup: &Popup, step: i32) {
    if popup.get_mask_mode() {
        return move_mask_selection(popup, step);
    }
    let is_item: Vec<bool> = popup.get_rows().iter().map(|row| !row.header).collect();
    let current = if popup.get_answer_selected() {
        Some(Selection::Answer)
    } else {
        usize::try_from(popup.get_selected())
            .ok()
            .map(Selection::Row)
    };
    match step_with_answer(popup.get_has_answer(), &is_item, current, step as isize) {
        Some(Selection::Answer) => {
            popup.set_answer_selected(true);
            popup.set_selected(-1);
        }
        Some(Selection::Row(index)) => {
            popup.set_answer_selected(false);
            popup.set_selected(index as i32);
        }
        None => {}
    }
}

/// Enters the command panel for `command` and draws it. Entering a command that works on clips asks
/// the clipboard for its recent texts once; the query edits that follow only redraw. The generator
/// panel clears `mask_mode`, so the next clip command asks again.
fn mask_panel(popup: &Popup, command: &mask_cmd::Command) {
    let clips = command.kind != mask_cmd::Kind::Generate;
    let entering = with_app(|app| !std::mem::replace(&mut app.mask_mode, clips));
    if entering {
        popup.set_rows(ModelRc::default());
        popup.set_searching(false);
        if clips {
            with_history(|history| {
                history.client.send(ClipboardCommand::RecentText {
                    limit: mask_cmd::MAX_CLIPS,
                });
            });
        }
    }
    popup.set_answer_selected(false);
    popup.set_selected(-1);
    with_app(|app| app.mask_chosen = 0);
    show_mask(popup, command);
}

/// Draws the command panel from the clips and the chosen one. The rows are replaced only when they
/// change, so moving through the clips does not scroll the list back to the top.
fn show_mask(popup: &Popup, command: &mask_cmd::Command) {
    if command.kind == mask_cmd::Kind::Generate {
        return show_generate(popup, command);
    }
    let (card, copy, rows, previous, lines) = with_app(|app| {
        app.gen_cache = None;
        let masks = app.settings.compiled_masks();
        let entries = app.settings.mask_entries();
        let view = mask_cmd::view(command, &masks, &app.mask_clips, app.mask_chosen);
        let rows = mask_cmd::rows(&view, &app.mask_clips);
        let lines: Vec<MaskRow> = rows
            .iter()
            .map(|row| mask_line(row, &masks, &entries, &app.mask_clips))
            .collect();
        let input = mask_cmd::preview(&view.input, 60);
        let copy = view.outcome.as_ref().map(|outcome| outcome.output.clone());
        let card = view.outcome.map(|outcome| MaskCard {
            input: input.into(),
            output: mask_cmd::preview(&outcome.output, 60).into(),
            mask: outcome.mask.into(),
            count: if command.kind == mask_cmd::Kind::Clean {
                outcome.count as i32
            } else {
                0
            },
            generated: false,
        });
        let previous = std::mem::replace(&mut app.mask_rows, rows.clone());
        app.mask_copy = copy.clone();
        let lines = (previous != rows).then_some(lines);
        (card, copy, rows, previous, lines)
    });
    draw_panel(popup, card, lines, &previous, &rows, copy.is_some());
}

/// Draws the generator panel. The values of the request are made once and kept in
/// `AppState::gen_cache`, so redraws show the same ones until the request changes.
fn show_generate(popup: &Popup, command: &mask_cmd::Command) {
    let (card, copy, rows, previous, lines) = with_app(|app| {
        let language = english(&app.settings);
        let generators = app.settings.compiled_generators(language);
        let entries = app.settings.generator_entries(language);
        let options = app.settings.generate.options();
        let view = gen_cmd::view(command, &generators);
        let values = match view.request {
            Some(request) => gen_cmd::values(
                &mut app.gen_cache,
                request,
                &generators,
                options,
                &mut OsRandom,
            ),
            None => {
                app.gen_cache = None;
                None
            }
        };
        let (card, copy) = match (view.request, values.as_deref()) {
            (Some(request), Some(values)) => values
                .first()
                .map(|first| {
                    (
                        MaskCard {
                            input: gen_cmd::input(request, &generators).into(),
                            output: mask_cmd::preview(first, 60).into(),
                            mask: generators
                                .get(request.generator)
                                .map_or_else(String::new, |generator| generator.name.clone())
                                .into(),
                            count: request.amount as i32,
                            generated: true,
                        },
                        gen_cmd::copy_text(values),
                    )
                })
                .unzip(),
            _ => (None, None),
        };
        let rows = gen_cmd::rows(&view, card.is_some());
        let lines: Vec<MaskRow> = rows
            .iter()
            .map(|row| gen_line(row, &generators, &entries, options))
            .collect();
        let previous = std::mem::replace(&mut app.mask_rows, rows.clone());
        app.mask_copy = copy.clone();
        let lines = (previous != rows).then_some(lines);
        (card, copy, rows, previous, lines)
    });
    draw_panel(popup, card, lines, &previous, &rows, copy.is_some());
}

/// Draws the card, the lines, the selection and the hint of the command panel. The lines are
/// replaced only when `lines` is given, so moving through them keeps the list where it is.
fn draw_panel(
    popup: &Popup,
    card: Option<MaskCard>,
    lines: Option<Vec<MaskRow>>,
    previous: &[mask_cmd::Row],
    rows: &[mask_cmd::Row],
    has_copy: bool,
) {
    let has_card = card.is_some();
    popup.set_has_answer(false);
    popup.set_mask_mode(true);
    popup.set_has_mask_card(has_card);
    popup.set_mask_card(card.unwrap_or_default());
    if let Some(lines) = lines {
        popup.set_mask_rows(ModelRc::new(VecModel::from(lines)));
    }
    let selection = mask_cmd::settle(current_selection(popup), previous, rows, has_card);
    apply_selection(popup, selection);
    let action = mask_cmd::action(selection, rows, has_copy);
    popup.set_mask_action(mask_hint(action));
}

/// One line of the generator panel. `kind` 4 is its section header, 5 a generator (`index` is its
/// position, the detail its shape or its saved pattern) and 6 the line that generates again.
fn gen_line(
    row: &mask_cmd::Row,
    generators: &[tex_mask::Generator],
    entries: &[settings::GeneratorEntry],
    options: tex_mask::GenOptions,
) -> MaskRow {
    let (header, kind, index, label, detail) = match *row {
        mask_cmd::Row::Header(mask_cmd::Section::Generators) => {
            (true, 4, 0, String::new(), String::new())
        }
        mask_cmd::Row::Generator(index) => match generators.get(index) {
            Some(generator) => {
                let saved = entries
                    .iter()
                    .find(|entry| entry.name == generator.name)
                    .and_then(|entry| match &entry.source {
                        tex_mask::GenSource::Pattern(pattern) => {
                            Some(mask_cmd::preview(pattern, 80))
                        }
                        tex_mask::GenSource::Builtin(_) => None,
                    });
                let detail = gen_cmd::detail(generator, options)
                    .or(saved)
                    .unwrap_or_default();
                (false, 5, index, generator.name.clone(), detail)
            }
            None => (false, 0, 0, String::new(), String::new()),
        },
        mask_cmd::Row::Again => (false, 6, 0, String::new(), String::new()),
        _ => (false, 0, 0, String::new(), String::new()),
    };
    MaskRow {
        header,
        kind,
        index: index as i32,
        label: label.into(),
        detail: detail.into(),
    }
}

/// One line of the command panel. `kind` tells the Slint side what the line is: 0 and 1 are the
/// section headers, 2 a suggested mask (`index` is its position in the masks) and 3 a clip.
fn mask_line(
    row: &mask_cmd::Row,
    masks: &[tex_mask::Compiled],
    entries: &[settings::MaskEntry],
    clips: &[String],
) -> MaskRow {
    let (header, kind, index, label, detail) = match *row {
        mask_cmd::Row::Header(mask_cmd::Section::Masks) => {
            (true, 0, 0, String::new(), String::new())
        }
        mask_cmd::Row::Header(mask_cmd::Section::History) => {
            (true, 1, 0, String::new(), String::new())
        }
        mask_cmd::Row::Suggestion(index) => {
            let name = masks
                .get(index)
                .map_or_else(String::new, |mask| mask.name.clone());
            let pattern = entries
                .iter()
                .find(|entry| entry.name == name)
                .map_or_else(String::new, |entry| mask_cmd::preview(&entry.pattern, 80));
            (false, 2, index, name, pattern)
        }
        mask_cmd::Row::Clip(index) => {
            let text = clips
                .get(index)
                .map_or_else(String::new, |clip| mask_cmd::preview(clip, 80));
            (false, 3, index, text, String::new())
        }
        mask_cmd::Row::Header(mask_cmd::Section::Generators)
        | mask_cmd::Row::Generator(_)
        | mask_cmd::Row::Again => (false, 0, 0, String::new(), String::new()),
    };
    MaskRow {
        header,
        kind,
        index: index as i32,
        label: label.into(),
        detail: detail.into(),
    }
}

fn current_selection(popup: &Popup) -> Option<Selection> {
    if popup.get_answer_selected() {
        Some(Selection::Answer)
    } else {
        usize::try_from(popup.get_selected())
            .ok()
            .map(Selection::Row)
    }
}

fn apply_selection(popup: &Popup, selection: Option<Selection>) {
    match selection {
        Some(Selection::Answer) => {
            popup.set_answer_selected(true);
            popup.set_selected(-1);
        }
        Some(Selection::Row(index)) => {
            popup.set_answer_selected(false);
            popup.set_selected(index as i32);
        }
        None => {
            popup.set_answer_selected(false);
            popup.set_selected(-1);
        }
    }
}

fn move_mask_selection(popup: &Popup, step: i32) {
    let is_item = with_app(|app| {
        app.mask_rows
            .iter()
            .map(|row| !matches!(row, mask_cmd::Row::Header(_)))
            .collect::<Vec<bool>>()
    });
    if let Some(next) = step_with_answer(
        popup.get_has_mask_card(),
        &is_item,
        current_selection(popup),
        step as isize,
    ) {
        select_mask(popup, Some(next));
    }
}

/// Moves the panel's selection. Landing on a clip makes it the one the card works on.
fn select_mask(popup: &Popup, selection: Option<Selection>) {
    apply_selection(popup, selection);
    match selection.and_then(|selection| clip_at(popup, selection)) {
        Some(clip) => {
            with_app(|app| app.mask_chosen = clip);
            if let Some(command) = mask_cmd::parse(&full_query(popup)) {
                show_mask(popup, &command);
            }
        }
        None => refresh_mask_action(popup),
    }
}

fn clip_at(popup: &Popup, selection: Selection) -> Option<usize> {
    let Selection::Row(index) = selection else {
        return None;
    };
    let row = popup.get_mask_rows().row_data(index)?;
    if row.header || row.kind != 3 {
        return None;
    }
    usize::try_from(row.index).ok()
}

fn refresh_mask_action(popup: &Popup) {
    let selection = current_selection(popup);
    let action =
        with_app(|app| mask_cmd::action(selection, &app.mask_rows, app.mask_copy.is_some()));
    popup.set_mask_action(mask_hint(action));
}

fn mask_hint(action: mask_cmd::Action) -> i32 {
    match action {
        mask_cmd::Action::Nothing => 0,
        mask_cmd::Action::Copy => 1,
        mask_cmd::Action::Choose(_) => 2,
        mask_cmd::Action::Again => 3,
        mask_cmd::Action::ChooseGenerator(_) => 4,
    }
}

/// Copies the whole result of the card or the chosen clip, then closes the popup.
fn copy_mask(popup: &Popup) {
    let copy = with_app(|app| app.mask_copy.clone());
    if let Some(text) = copy {
        let _ = write_text(&text);
        close_popup(popup);
        hud::show(hud::Message::Copied);
    }
}

/// Enter on a line of the command panel: copies the result, or completes the query with the
/// suggested mask and puts the cursor at its end.
fn activate_mask(popup: &Popup, index: i32, client: &SearchClient) {
    let Some(command) = mask_cmd::parse(&full_query(popup)) else {
        return;
    };
    let selection = usize::try_from(index).ok().map(Selection::Row);
    let action =
        with_app(|app| mask_cmd::action(selection, &app.mask_rows, app.mask_copy.is_some()));
    match action {
        mask_cmd::Action::Copy => copy_mask(popup),
        mask_cmd::Action::Choose(mask) => {
            let (name, view) = with_app(|app| {
                let masks = app.settings.compiled_masks();
                let name = masks
                    .get(mask)
                    .map_or_else(String::new, |mask| mask.name.clone());
                let view = mask_cmd::view(&command, &masks, &app.mask_clips, app.mask_chosen);
                (name, view)
            });
            let query = mask_cmd::complete(&command, &view, &name);
            set_full_query(popup, &query);
            search(popup, client);
            popup.invoke_cursor_to(popup.get_query().len() as i32);
        }
        mask_cmd::Action::ChooseGenerator(generator) => {
            let name = with_app(|app| {
                app.settings
                    .compiled_generators(english(&app.settings))
                    .get(generator)
                    .map_or_else(String::new, |generator| generator.name.clone())
            });
            let query = gen_cmd::complete(&command, &name);
            set_full_query(popup, &query);
            search(popup, client);
            popup.invoke_cursor_to(popup.get_query().len() as i32);
        }
        mask_cmd::Action::Again => {
            with_app(|app| app.gen_cache = None);
            show_mask(popup, &command);
        }
        mask_cmd::Action::Nothing => {}
    }
}

/// The clipboard's recent texts for the command panel. They are kept only while the panel waits
/// for them, so they never outlive it.
fn recent_texts(windows: &Windows, texts: Vec<(i64, String)>) {
    let waiting = with_app(|app| {
        if app.mask_mode {
            let recent: Vec<String> = texts.into_iter().map(|(_, text)| text).collect();
            app.mask_clips = match &app.mask_seed_text {
                Some(seed) => mask_cmd::with_seed(seed, recent),
                None => recent,
            };
        }
        app.mask_mode
    });
    let Some(popup) = windows.popup.upgrade() else {
        return;
    };
    if waiting
        && popup.window().is_visible()
        && let Some(command) = mask_cmd::parse(&full_query(&popup))
    {
        show_mask(&popup, &command);
    }
}

/// Leaves the command panel, if it is showing, and forgets its clips and selection.
fn leave_mask(popup: &Popup) {
    with_app(|app| app.clear_mask());
    if popup.get_mask_mode() {
        popup.set_mask_mode(false);
        popup.set_has_mask_card(false);
        popup.set_mask_rows(ModelRc::default());
        popup.set_mask_action(0);
        popup.set_answer_selected(false);
        popup.set_selected(-1);
    }
}

fn show_event(windows: &Windows, event: Event, latest: &Latest) {
    let popup = windows.popup.upgrade();
    let settings = windows.settings.upgrade();
    match event {
        Event::Results(results) => {
            let Some(popup) = popup else {
                return;
            };
            if full_query(&popup).trim().is_empty()
                || popup.get_mask_mode()
                || popup.get_browsing()
                || !latest.is(results.id)
            {
                return;
            }
            let store_apps = store().apps();
            let filter = current_filter(&popup);
            let (show_apps, favorites) = with_app(|app| {
                let favorites: Vec<Favorite> = app
                    .favorites
                    .matching(&full_query(&popup), filter, app.shown())
                    .into_iter()
                    .cloned()
                    .collect();
                (app.settings.search.show_apps, favorites)
            });
            let totals = Totals::new(
                results.counts,
                store::extra_apps(&results.hits, &store_apps, &full_query(&popup), show_apps),
            );
            set_tab_counts(&popup, Some(totals));
            let hits = store::merge(
                results.hits,
                &store_apps,
                &full_query(&popup),
                filter,
                show_apps,
                (search_client::LIMIT as usize).saturating_sub(favorites.len()),
            );
            let favorites: Vec<&Favorite> = favorites.iter().collect();
            let rows = with_favorites(build_rows(&hits, &store_apps), &favorites, &store_apps);
            let rows = command_rows(rows, &full_query(&popup), filter);
            let selected = initial_selection(&rows);
            disarm(&popup);
            ensure_bin(&popup, &rows);
            let model = result_model(&rows);
            let header = totals.without_favorites(&favorites);
            for (index, total) in header_totals(&rows, header).into_iter().enumerate() {
                if let Some(mut row) = model.row_data(index)
                    && total > 0
                {
                    row.total = total as i32;
                    model.set_row_data(index, row);
                }
            }
            popup.set_rows(model);
            popup.set_selected(if popup.get_answer_selected() {
                -1
            } else {
                selected.map_or(-1, |index| index as i32)
            });
            popup.set_service_unavailable(false);
            popup.set_searching(false);
        }
        Event::Status(volumes) => {
            let separator = app::digit_separator(with_app(|app| app.settings.general.language));
            if let Some(popup) = popup {
                let (indexing, failed) = status_parts(&volumes);
                popup.set_status_indexing(indexing.into());
                popup.set_status_failed(failed.into());
                let (letters, total) = ready_summary(&volumes);
                popup.set_status_ready_letters(letters.into());
                popup.set_status_ready_total(group_digits(total, separator).into());
                popup.set_service_unavailable(false);
            }
            if let Some(settings) = settings {
                let drives: Vec<DriveRow> = volumes
                    .iter()
                    .map(|volume| drive_row(volume, separator))
                    .collect();
                settings.set_drives(ModelRc::new(VecModel::from(drives)));
                settings.set_drives_unavailable(false);
            }
        }
        Event::Unavailable => {
            if let Some(popup) = popup {
                if !popup.get_mask_mode() && !popup.get_browsing() {
                    let rows =
                        command_rows(Vec::new(), &full_query(&popup), current_filter(&popup));
                    disarm(&popup);
                    ensure_bin(&popup, &rows);
                    popup.set_rows(result_model(&rows));
                    popup.set_selected(if popup.get_answer_selected() {
                        -1
                    } else {
                        initial_selection(&rows).map_or(-1, |index| index as i32)
                    });
                }
                set_tab_counts(&popup, None);
                popup.set_service_unavailable(true);
                popup.set_searching(false);
            }
            if let Some(settings) = settings {
                settings.set_drives(ModelRc::default());
                settings.set_drives_unavailable(true);
            }
        }
    }
}

fn drive_row(volume: &VolumeStatus, separator: char) -> DriveRow {
    let mut row = DriveRow {
        letter: volume.letter.to_string().into(),
        ..Default::default()
    };
    match &volume.state {
        VolumeState::Indexing { percent } => {
            row.state = 0;
            row.percent = i32::from(*percent);
        }
        VolumeState::Ready { entries } => {
            row.state = 1;
            row.entries = group_digits(u64::from(*entries), separator).into();
        }
        VolumeState::Failed { reason } => {
            row.state = 2;
            row.reason = reason.as_str().into();
        }
    }
    row
}

/// The tag shown on a row: 0 none, 1 App, 2 Store.
fn result_tag(is_app: bool, path: &str) -> i32 {
    match (is_app, store::is_store_path(path)) {
        (false, _) => 0,
        (true, false) => 1,
        (true, true) => 2,
    }
}

/// An empty row that is not a command.
fn blank_row() -> ResultRow {
    ResultRow {
        window_cmd: -1,
        sys_cmd: -1,
        text_cmd: -1,
        capture_cmd: -1,
        ..Default::default()
    }
}

fn is_command(row: &ResultRow) -> bool {
    row.window_cmd >= 0 || row.sys_cmd >= 0 || row.text_cmd >= 0 || row.capture_cmd >= 0
}

fn header_row(category: Category, count: usize) -> ResultRow {
    ResultRow {
        header: true,
        category: category.index(),
        count: count as i32,
        ..blank_row()
    }
}

/// The popup row of a command. A window command carries the part of the work area it takes and the
/// empty bin command what the bin holds, once it is known.
fn command_row(
    command: catalog::Command,
    name: &str,
    hint: &str,
    bin: Option<BinInfo>,
    decimal: char,
) -> ResultRow {
    let mut row = ResultRow {
        title: name.into(),
        short_folder: hint.into(),
        ..blank_row()
    };
    let index = command.index();
    match command {
        catalog::Command::Window(command) => {
            row.tag = 3;
            row.window_cmd = index;
            (row.fx, row.fy, row.fw, row.fh) = window_cmd::fractions(command);
        }
        catalog::Command::System(command) => {
            row.tag = 4;
            row.sys_cmd = index;
            if command == sys_cmd::Command::EmptyBin {
                fill_bin(&mut row, bin, decimal);
            }
        }
        catalog::Command::Capture(_) => {
            row.tag = 5;
            row.capture_cmd = index;
        }
        catalog::Command::Text(_) => {
            row.tag = 6;
            row.text_cmd = index;
        }
    }
    row
}

/// Puts the recycle bin's items and size on the empty bin row.
fn fill_bin(row: &mut ResultRow, bin: Option<BinInfo>, decimal: char) {
    let Some(info) = bin else {
        return;
    };
    if info.items == 0 {
        row.bin_state = 1;
        return;
    }
    let size = size_parts(info.bytes, decimal);
    row.bin_state = 2;
    row.bin_items = i32::try_from(info.items).unwrap_or(i32::MAX);
    row.bin_size = size.value.into();
    row.bin_unit = size.unit;
}

/// The rows of a search plus, on the All tab, the available commands the query asks for.
fn command_rows(rows: Vec<Row>, query: &str, filter: Filter) -> Vec<Row> {
    if filter != Filter::All {
        return rows;
    }
    let english = with_app(|app| english(&app.settings));
    with_commands(rows, query, english, available_commands(filter))
}

fn available_commands(filter: Filter) -> Available {
    let all_tab = filter == Filter::All;
    with_app(|app| {
        let search = &app.settings.search;
        Available {
            windows: window_available(
                search.window_commands,
                all_tab,
                app.window_target.is_some(),
                false,
            ),
            system: group_available(search.system_commands, all_tab, false)
                .then_some(app.hibernate),
            capture: group_available(search.capture_commands, all_tab, false),
        }
    })
}

/// Starts reading the recycle bin, once for each popup opening, when its row is about to show.
fn ensure_bin(popup: &Popup, rows: &[Row]) {
    let wanted = rows.iter().any(|row| {
        matches!(
            row,
            Row::Command {
                command: catalog::Command::System(sys_cmd::Command::EmptyBin),
                ..
            }
        )
    });
    let generation = META.with_borrow(|cache| cache.generation());
    if !wanted || !with_app(|app| app.bin.want(generation)) {
        return;
    }
    let popup = popup.as_weak();
    std::thread::spawn(move || {
        let info = recycle_bin();
        let _ = popup.upgrade_in_event_loop(move |popup| bin_loaded(&popup, generation, info));
    });
}

/// The bin was read: shows it on the empty bin row, unless the popup was opened again meanwhile.
fn bin_loaded(popup: &Popup, generation: u64, info: Option<BinInfo>) {
    if META.with_borrow(|cache| cache.generation()) != generation
        || !with_app(|app| app.bin.set(generation, info))
    {
        return;
    }
    let decimal = app::decimal_separator(with_app(|app| app.settings.general.language));
    let rows = popup.get_rows();
    for index in 0..rows.row_count() {
        if let Some(mut row) = rows.row_data(index)
            && row.sys_cmd == sys_cmd::Command::EmptyBin.index()
        {
            fill_bin(&mut row, info, decimal);
            rows.set_row_data(index, row);
        }
    }
}

fn to_result_row(row: &Row, count: usize, viewer_exts: &[String]) -> ResultRow {
    match row {
        Row::Header(category) => header_row(*category, count),
        Row::Command {
            command,
            name,
            hint,
            ..
        } => {
            let generation = META.with_borrow(|cache| cache.generation());
            let (bin, decimal) = with_app(|app| {
                (
                    app.bin.info(generation),
                    app::decimal_separator(app.settings.general.language),
                )
            });
            command_row(*command, name, hint, bin, decimal)
        }
        Row::Item {
            name,
            folder,
            path,
            is_dir,
            is_app,
        } => {
            let mut result = ResultRow {
                header: false,
                title: name.as_str().into(),
                folder: folder.as_str().into(),
                short_folder: short_path(folder).into(),
                path: path.as_str().into(),
                is_dir: *is_dir,
                is_app: *is_app,
                store: store::is_store_path(path),
                readable: readable(name, *is_dir, *is_app, viewer_exts),
                file_icon: file_icon(name).index(),
                favorite: with_app(|app| app.favorites.contains(path)),
                tag: result_tag(*is_app, path),
                ..blank_row()
            };
            if wants_icon(path, *is_dir, *is_app) {
                ICONS.with_borrow_mut(|cache| match cache.get(path) {
                    Some(IconState::Loaded(icon)) => {
                        result.icon = icon.clone();
                        result.has_icon = true;
                    }
                    Some(_) => {}
                    None => {
                        if cache.mark_requested(path) {
                            icon_loader().request(path.clone());
                        }
                    }
                });
            }
            result
        }
    }
}

/// Runs `command` on `window`. `true` when it was applied (or there was nothing to restore), `false`
/// when the window is gone or Windows refused. Where the window was is kept only after a success.
fn run_window_command(window: isize, command: window_cmd::Command) -> bool {
    use window_cmd::Command;
    let Some(info) = window_info(window) else {
        return false;
    };
    let area = info.area.rect();
    let applied = match command {
        Command::Maximize => maximize_window(window),
        Command::Restore => {
            if info.maximized || info.minimized {
                return restore_window(window);
            }
            let saved = with_app(|app| app.window_before.get(&window).copied());
            return saved.is_none_or(|frame| place_window(window, frame));
        }
        _ if command.is_display() => {
            let areas: Vec<_> = monitors().iter().map(|monitor| monitor.rect()).collect();
            let step = if command == Command::NextDisplay {
                1
            } else {
                -1
            };
            let Some(from) = areas.iter().position(|other| *other == area) else {
                return false;
            };
            let to = window_cmd::neighbor(&areas, from, step);
            let frame = window_cmd::on_display(info.frame, areas[from], areas[to]);
            let placed = place_window(window, frame);
            if placed && info.maximized {
                maximize_window(window);
            }
            placed
        }
        _ => window_cmd::target(command, area, info.frame)
            .is_some_and(|frame| place_window(window, frame)),
    };
    if applied {
        with_app(|app| {
            if info.maximized {
                app.window_before.remove(&window);
            } else {
                window_cmd::remember(&mut app.window_before, window, info.frame, |other| {
                    window_info(other).is_some()
                });
            }
        });
    }
    applied
}

/// Enter, a double click or the panel on a window command: applies it to the window that was in
/// front and closes the popup, which gives the focus back to it. On failure the popup stays open.
fn apply_window(popup: &Popup, index: i32) {
    let Some(command) =
        row_at_index(popup, index).and_then(|row| window_cmd::Command::from_index(row.window_cmd))
    else {
        return;
    };
    let target = with_app(|app| app.window_target.as_ref().map(|(window, _)| *window));
    if target.is_some_and(|window| run_window_command(window, command)) {
        close_popup(popup);
    } else {
        popup.invoke_show_toast(2);
    }
}

/// Forgets the system command that waited for a second Enter. `true` when there was one.
fn disarm(popup: &Popup) -> bool {
    let was = with_app(|app| app.sys_pending.take()).is_some();
    popup.set_armed_cmd(-1);
    was
}

/// Enter, a double click or the panel on a system command. One that asks for confirmation is
/// armed by the first press and runs on the next press that is not a key repeat; the others run
/// at once. Closing the popup gives the focus back before the command runs.
fn run_sys_row(popup: &Popup, index: i32, repeat: bool) {
    let Some(command) =
        row_at_index(popup, index).and_then(|row| sys_cmd::Command::from_index(row.sys_cmd))
    else {
        return;
    };
    let query = full_query(popup).to_string();
    let press = with_app(|app| sys_cmd::press(app.sys_pending.as_ref(), command, &query, repeat));
    match press {
        sys_cmd::Press::Ignore => {}
        sys_cmd::Press::Arm => {
            let generation = META.with_borrow(|cache| cache.generation());
            let empty = command == sys_cmd::Command::EmptyBin
                && with_app(|app| app.bin.info(generation)).is_some_and(|info| info.items == 0);
            if empty {
                popup.invoke_show_toast(3);
                return;
            }
            with_app(|app| {
                app.sys_pending = Some(sys_cmd::Pending {
                    command,
                    armed_at_query: query,
                });
            });
            popup.set_armed_cmd(command.index());
        }
        sys_cmd::Press::Run => {
            disarm(popup);
            execute_system(popup, command);
        }
    }
}

/// Closes the popup and runs `command`. The call goes on its own thread, since emptying the bin
/// and telling the windows about the theme can take a while; when Windows refuses it the popup
/// comes back with the same query and a toast.
fn execute_system(popup: &Popup, command: sys_cmd::Command) {
    use sys_cmd::Command;
    let action = match command {
        Command::OpenBin => {
            if open_path("shell:RecycleBinFolder").is_ok() {
                close_popup(popup);
            } else {
                popup.invoke_show_toast(TOAST_COMMAND_FAILED);
            }
            return;
        }
        Command::Lock => SystemAction::Lock,
        Command::Sleep => SystemAction::Sleep,
        Command::Hibernate => SystemAction::Hibernate,
        Command::ScreenOff => SystemAction::ScreenOff,
        Command::SignOut => SystemAction::SignOut,
        Command::Restart => SystemAction::Restart,
        Command::ShutDown => SystemAction::ShutDown,
        Command::EmptyBin => SystemAction::EmptyBin,
        Command::ToggleDark => SystemAction::ToggleDark,
    };
    close_popup(popup);
    std::thread::spawn(move || {
        if action == SystemAction::ScreenOff {
            std::thread::sleep(Duration::from_millis(500));
        }
        if !run_system(action) {
            let _ = slint::invoke_from_event_loop(|| reopen_after_failure(TOAST_COMMAND_FAILED));
        }
    });
}

/// Enter or a double click on a text command: its word goes to the search field and becomes the
/// chip, which opens its panel. What was typed after the word goes along.
fn complete_text(popup: &Popup, client: &SearchClient, index: i32) {
    let Some(command) =
        row_at_index(popup, index).and_then(|row| text_cmd::Command::from_index(row.text_cmd))
    else {
        return;
    };
    let typed = full_query(popup);
    let term = browse_term(&typed).unwrap_or_default();
    let query = command.completion(with_app(|app| english(&app.settings)), term);
    set_full_query(popup, &query);
    search(popup, client);
    popup.invoke_cursor_to(popup.get_query().len() as i32);
}

/// A command failed after the popup closed: it opens again with the query it had and says so.
fn reopen_after_failure(toast: i32) {
    let Some((windows, client)) = REOPEN.with_borrow(Clone::clone) else {
        return;
    };
    with_app(|app| app.reopen_keeps = true);
    show_popup(&windows, &client);
    if let Some(popup) = windows.popup.upgrade() {
        popup.invoke_show_toast(toast);
    }
}

/// Opens the row, or shows it in its folder. `alternate` (Ctrl+Enter) does the action the
/// Enter key setting does not.
fn activate(popup: &Popup, client: &SearchClient, index: i32, alternate: bool, repeat: bool) {
    if let Some(row) = row_at_index(popup, index) {
        if row.window_cmd >= 0 {
            if !alternate {
                apply_window(popup, index);
            }
            return;
        }
        if row.sys_cmd >= 0 {
            if !alternate {
                run_sys_row(popup, index, repeat);
            }
            return;
        }
        if row.capture_cmd >= 0 {
            if !alternate && !repeat {
                capture::run(popup, index);
            }
            return;
        }
        if row.text_cmd >= 0 {
            if !alternate && !repeat {
                complete_text(popup, client, index);
            }
            return;
        }
    }
    let reveal_by_default = with_app(|app| app.settings.search.enter_action == EnterAction::Reveal);
    open_row(popup, index, alternate != reveal_by_default);
}

/// Opens the row, or shows it in its folder when `reveal` (a Store app always opens).
fn open_row(popup: &Popup, index: i32, reveal: bool) {
    let Some(row) = usize::try_from(index)
        .ok()
        .and_then(|index| popup.get_rows().row_data(index))
    else {
        return;
    };
    if row.header || is_command(&row) {
        return;
    }
    let reveal = reveal && !store::is_store_path(&row.path);
    let opened = if reveal {
        reveal_in_folder(&row.path)
    } else {
        open_path(&row.path)
    };
    if opened.is_ok() {
        if !reveal && row.is_app {
            with_app(|app| {
                if app.settings.search.suggestions {
                    app.usage.record(&row.path, usage::now());
                    app.save_usage();
                }
            });
        }
        hide_popup(popup);
    }
}

/// The selected popup row, when it is an item.
fn row_at_index(popup: &Popup, index: i32) -> Option<ResultRow> {
    usize::try_from(index)
        .ok()
        .and_then(|index| popup.get_rows().row_data(index))
        .filter(|row| !row.header)
}

fn read_row(popup: &Popup, windows: &Windows, index: i32) {
    if let Some(row) = row_at_index(popup, index).filter(|row| row.readable) {
        reader_client::open(windows, std::path::Path::new(row.path.as_str()));
    }
}

/// Ctrl+Shift+C or the panel: copies the full path and keeps the popup open.
fn copy_path(popup: &Popup, index: i32) {
    let Some(row) = row_at_index(popup, index).filter(|row| !row.store && !is_command(row)) else {
        return;
    };
    if write_text(&row.path).is_ok() {
        popup.invoke_show_toast(0);
    }
}

/// The panel's "Copy name": the file name with its extension, or the title when the path has none.
fn copy_name(popup: &Popup, index: i32) {
    let Some(row) = row_at_index(popup, index).filter(|row| !row.store && !is_command(row)) else {
        return;
    };
    let name = std::path::Path::new(row.path.as_str())
        .file_name()
        .map_or_else(
            || row.title.to_string(),
            |name| name.to_string_lossy().into(),
        );
    if write_text(&name).is_ok() {
        popup.invoke_show_toast(1);
    }
}

/// Ctrl+Shift+Enter or the panel: runs an app with the administrator prompt. The popup closes
/// first, because the prompt blocks until the user answers; a refused prompt is not an error.
fn open_as_admin(popup: &Popup, index: i32) {
    let Some(row) = row_at_index(popup, index).filter(|row| row.is_app && !row.store) else {
        return;
    };
    hide_popup(popup);
    if open_path_as_admin(&row.path) {
        with_app(|app| {
            if app.settings.search.suggestions {
                app.usage.record(&row.path, usage::now());
                app.save_usage();
            }
        });
    }
}

/// Builds the panel rows of `entries` at the positions in `visible`, with the labels and keys the
/// kit's `ActionLabels` holds. `swapped` tells that the second action of a pair is on Enter.
fn panel_rows<C: ComponentHandle>(
    window: &C,
    entries: &[actions::Entry],
    visible: &[usize],
    swapped: bool,
    favorite: bool,
) -> ModelRc<PanelRow>
where
    for<'a> ActionLabels<'a>: slint::Global<'a, C>,
{
    let table = window.global::<ActionLabels>();
    let labels = table.get_labels();
    let mut previous = None;
    let rows: Vec<PanelRow> = visible
        .iter()
        .filter_map(|&position| entries.get(position))
        .map(|entry| {
            let id = entry.action.id();
            let row = PanelRow {
                label: usize::try_from(actions::label_id(entry.action, favorite))
                    .ok()
                    .and_then(|index| labels.row_data(index))
                    .unwrap_or_default(),
                keys: table.invoke_keys(id, swapped),
                separator_before: previous.is_some_and(|group| group != entry.group),
            };
            previous = Some(entry.group);
            row
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
}

/// Ctrl+K or the "Actions" button: lists what the selected row can do.
fn open_actions(popup: &Popup) {
    let Some(row) = row_at_index(popup, popup.get_selected()) else {
        return;
    };
    let facts = actions::RowFacts {
        is_app: row.is_app,
        is_store: row.store,
        is_dir: row.is_dir,
        readable: row.readable,
        favorite: row.favorite,
        suggested: row.suggested,
        window_cmd: row.window_cmd >= 0,
        runs: row.sys_cmd >= 0 || row.capture_cmd >= 0,
    };
    let reveal_first = with_app(|app| app.settings.search.enter_action == EnterAction::Reveal);
    let entries = actions::popup_actions(&facts, reveal_first);
    let swapped = reveal_first && !row.store;
    let visible: Vec<usize> = (0..entries.len()).collect();
    popup.set_panel_rows(panel_rows(popup, &entries, &visible, swapped, row.favorite));
    popup.set_panel_title(row.title);
    PANEL.with_borrow_mut(|panel| {
        *panel = PanelState {
            entries,
            visible,
            swapped,
            favorite: row.favorite,
        };
    });
}

/// The panel's search field changed: keeps the actions whose label has every word and returns
/// the rows to show.
fn filter_actions<C: ComponentHandle>(window: &C, text: &str) -> ModelRc<PanelRow>
where
    for<'a> ActionLabels<'a>: slint::Global<'a, C>,
{
    let labels: Vec<String> = window
        .global::<ActionLabels>()
        .get_labels()
        .iter()
        .map(|label| label.to_string())
        .collect();
    let (entries, swapped, favorite) =
        PANEL.with_borrow(|panel| (panel.entries.clone(), panel.swapped, panel.favorite));
    let visible = actions::filter(&entries, &labels, text, favorite);
    let rows = panel_rows(window, &entries, &visible, swapped, favorite);
    PANEL.with_borrow_mut(|panel| panel.visible = visible);
    rows
}

/// The action on the panel row `index`, as the filter leaves them.
fn panel_action(index: i32) -> Option<actions::Action> {
    PANEL.with_borrow(|panel| {
        usize::try_from(index)
            .ok()
            .and_then(|index| panel.visible.get(index))
            .and_then(|&position| panel.entries.get(position))
            .map(|entry| entry.action)
    })
}

/// Enter or a click on a panel row: does what the shortcut of that action does.
fn run_action(popup: &Popup, windows: &Windows, index: i32) {
    let action = panel_action(index);
    let selected = popup.get_selected();
    match action {
        Some(actions::Action::Open) => open_row(popup, selected, false),
        Some(actions::Action::Reveal) => open_row(popup, selected, true),
        Some(actions::Action::OpenAsAdmin) => open_as_admin(popup, selected),
        Some(actions::Action::Read) => read_row(popup, windows, selected),
        Some(actions::Action::CopyPath) => copy_path(popup, selected),
        Some(actions::Action::CopyName) => copy_name(popup, selected),
        Some(actions::Action::ToggleFavorite) => toggle_favorite(popup, selected),
        Some(actions::Action::RemoveSuggestion) => remove_suggestion(popup, selected),
        Some(actions::Action::Apply) => apply_window(popup, selected),
        Some(actions::Action::Run) => {
            let is_capture = row_at_index(popup, selected).is_some_and(|row| row.capture_cmd >= 0);
            if is_capture {
                capture::run(popup, selected);
            } else {
                run_sys_row(popup, selected, false);
            }
        }
        _ => {}
    }
}

/// Stores a freshly loaded icon and puts it on every visible row for that path.
fn icon_loaded(popup: &Popup, path: String, pixels: Option<IconPixels>) {
    let image = pixels.map(|pixels| {
        Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            &pixels.rgba,
            pixels.width,
            pixels.height,
        ))
    });
    ICONS.with_borrow_mut(|cache| cache.store(path.clone(), image.clone()));
    let Some(image) = image else {
        return;
    };
    let rows = popup.get_rows();
    for index in 0..rows.row_count() {
        if let Some(mut row) = rows.row_data(index)
            && wants_icon(&row.path, row.is_dir, row.is_app)
            && row.path == path.as_str()
        {
            row.icon = image.clone();
            row.has_icon = true;
            rows.set_row_data(index, row);
        }
    }
}

fn wire_history(window: &HistoryWindow, windows: &Windows, client: &SearchClient) {
    window.on_dismissed({
        let window = window.as_weak();
        move || {
            if let Some(window) = window.upgrade() {
                hide_history(&window);
            }
        }
    });
    window.window().on_winit_window_event({
        let window = window.as_weak();
        let windows = windows.clone();
        move |_, event| {
            match event {
                WindowEvent::Focused(false) => {
                    let _ = window.upgrade_in_event_loop(|window| {
                        if window.window().is_visible()
                            && !window.get_renaming()
                            && !window.get_editing()
                        {
                            hide_history(&window);
                        }
                    });
                }
                WindowEvent::ThemeChanged(_) => theme_changed(&windows),
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    let _ = window.upgrade_in_event_loop(|window| {
                        shape_window(
                            window.window(),
                            window.get_tab_width(),
                            window.get_tab_height(),
                        );
                    });
                }
                _ => {}
            }
            EventResult::Propagate
        }
    });
    window.on_toggle_pause({
        let windows = windows.clone();
        move || toggle_pause(&windows)
    });
    window.on_query_edited({
        let window = window.as_weak();
        move |_| {
            if let Some(window) = window.upgrade() {
                load_history(&window);
            }
        }
    });
    window.on_filter_changed({
        let window = window.as_weak();
        move |_| {
            if let Some(window) = window.upgrade() {
                load_history(&window);
            }
        }
    });
    window.on_step({
        let window = window.as_weak();
        move |step| {
            if let Some(window) = window.upgrade() {
                with_history(|history| history.list.step(step as isize));
                sync_selection(&window);
            }
        }
    });
    window.on_step_grid({
        let window = window.as_weak();
        move |dx, dy, columns| {
            if let Some(window) = window.upgrade() {
                let columns = usize::try_from(columns).unwrap_or(1);
                with_history(|history| history.list.step_grid(dx as isize, dy as isize, columns));
                sync_selection(&window);
            }
        }
    });
    window.on_select({
        let window = window.as_weak();
        move |index| {
            if let (Some(window), Ok(index)) = (window.upgrade(), usize::try_from(index)) {
                with_history(|history| history.list.select_index(index));
                sync_selection(&window);
            }
        }
    });
    window.on_pick({
        let window = window.as_weak();
        move |index, alternate| {
            if let Some(window) = window.upgrade() {
                pick(&window, index, alternate);
            }
        }
    });
    window.on_toggle_favorite({
        let window = window.as_weak();
        move |index| {
            let Some(row) = window.upgrade().and_then(|window| row_at(&window, index)) else {
                return;
            };
            if let Ok(id) = row.id.parse() {
                send_history(ClipboardCommand::SetFavorite(id, !row.favorite));
            }
        }
    });
    window.on_rename({
        let window = window.as_weak();
        move |index, name| {
            let Some(window) = window.upgrade() else {
                return;
            };
            window.set_renaming(false);
            if let Some(id) = row_id(&window, index) {
                let name = (!name.trim().is_empty()).then(|| name.to_string());
                send_history(ClipboardCommand::Rename(id, name));
            }
        }
    });
    window.on_edit({
        let window = window.as_weak();
        move |index, text| {
            let Some(window) = window.upgrade() else {
                return;
            };
            window.set_action_error(0);
            if let Some(id) = row_id(&window, index) {
                with_history(|history| history.edit = Some((id, text.to_string())));
                send_history(ClipboardCommand::EditText(id, text.to_string()));
            }
        }
    });
    window.on_delete({
        let window = window.as_weak();
        move |index| {
            if let Some(id) = window.upgrade().and_then(|window| row_id(&window, index)) {
                send_history(ClipboardCommand::Delete(id));
            }
        }
    });
    window.on_load_more({
        let window = window.as_weak();
        move || {
            if let Some(window) = window.upgrade() {
                load_more(&window);
            }
        }
    });
    window.on_open_settings({
        let windows = windows.clone();
        let client = client.clone();
        move || {
            if let Some(window) = windows.history.upgrade() {
                hide_history(&window);
            }
            show_settings(&windows, &client, Some(CLIPBOARD_TAB));
        }
    });
    window.on_actions_requested({
        let window = window.as_weak();
        move || {
            if let Some(window) = window.upgrade() {
                open_history_actions(&window);
            }
        }
    });
    window.on_panel_filter_edited({
        let window = window.as_weak();
        move |text| {
            if let Some(window) = window.upgrade() {
                window.set_panel_rows(filter_actions(&window, &text));
            }
        }
    });
    window.on_panel_run({
        let window = window.as_weak();
        move |index| {
            if let (Some(window), Some(action)) = (window.upgrade(), panel_action(index)) {
                window.invoke_perform_action(action.id());
            }
        }
    });
    window.on_mask({
        let window = window.as_weak();
        let windows = windows.clone();
        let client = client.clone();
        move |index| {
            let Some(window) = window.upgrade() else {
                return;
            };
            if window.get_content_kind() != 0 || index != window.get_selected() {
                return;
            }
            let text = window.get_content_text().to_string();
            hide_history(&window);
            with_app(|app| app.mask_seed = Some(text));
            show_popup(&windows, &client);
        }
    });
}

/// Ctrl+K or the "Actions" button: lists what the selected entry can do.
fn open_history_actions(window: &HistoryWindow) {
    let Some(row) = row_at(window, window.get_selected()) else {
        return;
    };
    let paste_default = window.get_paste_by_default();
    let entries = actions::history_actions(row.kind == 0, paste_default);
    let swapped = !paste_default;
    let visible: Vec<usize> = (0..entries.len()).collect();
    window.set_panel_rows(panel_rows(
        window,
        &entries,
        &visible,
        swapped,
        row.favorite,
    ));
    PANEL.with_borrow_mut(|panel| {
        *panel = PanelState {
            entries,
            visible,
            swapped,
            favorite: row.favorite,
        };
    });
}

fn send_history(command: ClipboardCommand) {
    with_history(|history| history.client.send(command));
}

fn row_at(window: &HistoryWindow, index: i32) -> Option<HistoryRow> {
    window.get_rows().row_data(usize::try_from(index).ok()?)
}

fn row_id(window: &HistoryWindow, index: i32) -> Option<i64> {
    row_at(window, index)?.id.parse().ok()
}

fn toggle_history(windows: &Windows) {
    let Some(window) = windows.history.upgrade() else {
        return;
    };
    if window.window().is_visible() {
        hide_history(&window);
    } else {
        show_history(windows);
    }
}

/// Remembers the window to paste into, clears the search, loads the newest rows and opens
/// the history on the configured monitor with keyboard focus.
fn show_history(windows: &Windows) {
    let Some(window) = windows.history.upgrade() else {
        return;
    };
    let target = foreground_window();
    refresh_system_animations();
    apply_theme(windows);
    let (monitor, paused, paste) = with_app(|app| {
        app.paste_target = target;
        (
            app.settings.general.popup_monitor,
            app::capture_paused(&app.settings),
            app.settings.clipboard.on_pick == OnPick::CopyAndPaste,
        )
    });
    window.invoke_reset();
    window.set_paused(paused);
    window.set_paste_by_default(paste);
    window.set_unavailable(with_history(|history| history.unavailable.clone()).into());
    window.set_current_year(i32::from(local_time(now_ms()).year));
    sync_selection(&window);
    load_history(&window);
    let area = match monitor {
        PopupMonitor::Cursor => work_area_under_cursor(),
        PopupMonitor::Primary => primary_work_area(),
    };
    with_app(|app| app.hud_area = area);
    hud::hide();
    if let Some(area) = area {
        let (x, y) = placement::popup_origin(&area, placement::HISTORY_WIDTH);
        window.window().set_position(PhysicalPosition::new(x, y));
    }
    window.set_entering(true);
    if window.show().is_err() {
        return;
    }
    let _ = window.get_enter_alpha();
    window.set_entering(false);
    window.window().with_winit_window(|window| {
        window.set_skip_taskbar(true);
        window.focus_window();
    });
    shape_window(
        window.window(),
        window.get_tab_width(),
        window.get_tab_height(),
    );
}

/// Hides the history and drops its rows and content, so nothing stays in memory while closed.
fn hide_history(window: &HistoryWindow) {
    let _ = window.hide();
    window.set_renaming(false);
    window.set_editing(false);
    window.set_confirm_delete(false);
    clear_content(window);
    clear_detail(window);
    with_history(|history| {
        history.client.cancel_search();
        history.list = HistoryList::default();
        history.rows.set_vec(Vec::new());
        history.search = None;
        history.more = false;
        history.loading_more = false;
        history.shown = None;
        history.content = None;
        history.pick = None;
        history.edit = None;
    });
}

fn history_filter(window: &HistoryWindow) -> HistoryFilter {
    match window.get_filter() {
        1 => HistoryFilter::Favorites,
        2 => HistoryFilter::Text,
        3 => HistoryFilter::Images,
        _ => HistoryFilter::All,
    }
}

/// Asks for the rows of the current query and filter: the newest page, or a search.
fn load_history(window: &HistoryWindow) {
    let query = window.get_query().to_string();
    let filter = history_filter(window);
    window.set_searching(true);
    with_history(|history| {
        history.more = false;
        history.loading_more = false;
        if query.trim().is_empty() {
            history.client.cancel_search();
            history.search = None;
            history.client.send(ClipboardCommand::Page {
                filter,
                before: None,
            });
        } else {
            history.search = Some(history.client.search(query, filter));
        }
    });
}

/// Asks for the next page of the list or of the search when it may continue and none is on
/// its way.
fn load_more(window: &HistoryWindow) {
    let filter = history_filter(window);
    let query = window.get_query().to_string();
    with_history(|history| {
        if !history.more || history.loading_more {
            return;
        }
        let Some(before) = history.list.last() else {
            return;
        };
        history.loading_more = true;
        match history.search {
            Some(generation) => history
                .client
                .search_more(query, filter, before, generation),
            None => history.client.send(ClipboardCommand::Page {
                filter,
                before: Some(before),
            }),
        }
    });
}

fn clipboard_event(windows: &Windows, event: ClipboardEvent) {
    if let ClipboardEvent::RecentText(texts) = event {
        return recent_texts(windows, texts);
    }
    if let ClipboardEvent::Screenshot(saved) = event {
        return snip_client::saved(saved);
    }
    if let Some(settings) = windows.settings.upgrade() {
        match &event {
            ClipboardEvent::Usage(bytes) => {
                let decimal = app::decimal_separator(with_app(|app| app.settings.general.language));
                let size = size_parts(*bytes, decimal);
                settings.set_usage_value(size.value.into());
                settings.set_usage_unit(size.unit);
            }
            ClipboardEvent::Unavailable(reason) => {
                settings.set_history_unavailable(reason.as_str().into());
            }
            _ => {}
        }
    }
    let Some(window) = windows.history.upgrade() else {
        return;
    };
    let visible = window.window().is_visible();
    match event {
        ClipboardEvent::Unavailable(reason) => {
            window.set_unavailable(reason.as_str().into());
            window.set_searching(false);
            with_history(|history| history.unavailable = reason);
        }
        ClipboardEvent::Page { rows, append } => {
            let (current, loading_more) =
                with_history(|history| (history.search.is_none(), history.loading_more));
            if !visible || !current {
                return;
            }
            if append {
                if loading_more {
                    append_rows(&window, &rows, PAGE_SIZE);
                }
            } else {
                let more = rows.len() == PAGE_SIZE;
                replace_rows(&window, &rows, more);
            }
        }
        ClipboardEvent::SearchResults {
            generation,
            rows,
            append,
        } => {
            let (current, loading_more) =
                with_history(|history| (history.search == Some(generation), history.loading_more));
            if !visible || !current {
                return;
            }
            if append {
                if loading_more {
                    append_rows(&window, &rows, SEARCH_LIMIT);
                }
            } else {
                replace_rows(&window, &rows, rows.len() == SEARCH_LIMIT);
            }
        }
        ClipboardEvent::Added(summary, found) => {
            if visible {
                row_added(&window, &summary, found);
            }
        }
        ClipboardEvent::Changed(summary) => {
            if visible {
                row_changed(&window, &summary);
            }
        }
        ClipboardEvent::Removed(ids) => {
            if visible {
                remove_rows(&window, &ids);
            }
        }
        ClipboardEvent::Content(id, content) => content_arrived(&window, visible, id, content),
        ClipboardEvent::EditRefused(id, error) => {
            if visible {
                edit_refused(&window, id, error);
            }
        }
        ClipboardEvent::Usage(_) => {}
        ClipboardEvent::Detail(id, detail) => {
            if visible {
                detail_arrived(&window, id, detail);
            }
        }
        ClipboardEvent::RecentText(_) | ClipboardEvent::Screenshot(_) => {}
    }
}

fn history_rows(rows: &[Summary]) -> Vec<HistoryRow> {
    let now = local_time(now_ms());
    let language = with_app(|app| app.settings.general.language);
    let decimal = app::decimal_separator(language);
    let twelve_hour = app::is_english(language);
    rows.iter()
        .map(|row| history_row(row, now, decimal, twelve_hour))
        .collect()
}

fn history_row(summary: &Summary, now: LocalTime, decimal: char, twelve_hour: bool) -> HistoryRow {
    let when = when_parts(local_time(summary.copied_at), now, twelve_hour);
    let size = size_parts(summary.size, decimal);
    let pixels =
        |value: Option<u32>| value.map_or(0, |value| i32::try_from(value).unwrap_or(i32::MAX));
    let mut row = HistoryRow {
        id: summary.id.to_string().into(),
        kind: if summary.kind == Kind::Image { 1 } else { 0 },
        named: summary.name.is_some(),
        favorite: summary.favorite,
        day: when.day,
        time: when.time.into(),
        date_day: when.date[0],
        date_month: when.date[1],
        date_year: when.date[2],
        size_value: size.value.into(),
        size_unit: size.unit,
        width: pixels(summary.width),
        height: pixels(summary.height),
        ..Default::default()
    };
    match &summary.preview {
        Preview::Text(text) => row.title = summary.name.as_deref().unwrap_or(text).into(),
        Preview::Image(png) => {
            row.title = summary.name.as_deref().unwrap_or_default().into();
            if let Some(thumbnail) = decode_png(png) {
                row.thumbnail = rgba_image(&thumbnail);
            }
        }
        Preview::Unreadable => row.unreadable = true,
    }
    row
}

fn rgba_image(image: &Rgba) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &image.pixels,
        image.width,
        image.height,
    ))
}

/// Shows a new list (a page or search results) and selects its first row.
fn replace_rows(window: &HistoryWindow, rows: &[Summary], more: bool) {
    let model = history_rows(rows);
    with_history(|history| {
        history
            .list
            .replace(rows.iter().map(|row| row.id).collect());
        history.rows.set_vec(model);
        history.more = more;
        history.loading_more = false;
    });
    window.set_searching(false);
    window.invoke_scroll_to_top();
    sync_selection(window);
}

fn append_rows(window: &HistoryWindow, rows: &[Summary], page: usize) {
    let model = history_rows(rows);
    with_history(|history| {
        history.list.append(rows.iter().map(|row| row.id).collect());
        for row in model {
            history.rows.push(row);
        }
        history.more = rows.len() == page;
        history.loading_more = false;
    });
    sync_selection(window);
}

/// A new copy goes on top when the filter takes it and, during a search, the search finds it.
fn row_added(window: &HistoryWindow, summary: &Summary, found: bool) {
    let accepted = match history_filter(window) {
        HistoryFilter::All => true,
        HistoryFilter::Favorites => summary.favorite,
        HistoryFilter::Text => summary.kind == Kind::Text,
        HistoryFilter::Images => summary.kind == Kind::Image,
    };
    if !accepted || (!found && with_history(|history| history.search.is_some())) {
        return;
    }
    let row = history_rows(std::slice::from_ref(summary)).remove(0);
    with_history(|history| {
        history.list.insert_top(summary.id);
        history.rows.insert(0, row);
    });
    sync_selection(window);
}

/// Updates a row in place; an unfavorited row leaves the favorites filter. A saved edit
/// closes the editor and becomes the shown content.
fn row_changed(window: &HistoryWindow, summary: &Summary) {
    let edited = with_history(|history| {
        let saved = history
            .edit
            .take_if(|(id, _)| *id == summary.id)
            .map(|(id, text)| history.content = Some((id, Some(Content::Text(text)))));
        saved.is_some()
    });
    if edited {
        window.set_editing(false);
        window.set_action_error(0);
        show_content(window);
        with_history(|history| history.client.send(ClipboardCommand::Detail(summary.id)));
    }
    if history_filter(window) == HistoryFilter::Favorites && !summary.favorite {
        remove_rows(window, &[summary.id]);
        return;
    }
    let row = history_rows(std::slice::from_ref(summary)).remove(0);
    with_history(|history| {
        if let Some(index) = history.list.index_of(summary.id) {
            history.rows.set_row_data(index, row);
        }
    });
}

fn remove_rows(window: &HistoryWindow, ids: &[i64]) {
    let gone: HashSet<i64> = ids.iter().copied().collect();
    with_history(|history| {
        for index in (0..history.rows.row_count()).rev() {
            let removed = history
                .rows
                .row_data(index)
                .and_then(|row| row.id.parse().ok())
                .is_some_and(|id| gone.contains(&id));
            if removed {
                history.rows.remove(index);
            }
        }
        history.list.remove(ids);
        if history
            .content
            .as_ref()
            .is_some_and(|(id, _)| gone.contains(id))
        {
            history.content = None;
        }
    });
    sync_selection(window);
}

/// Puts the list's selection on screen; a new selection closes the editors and shows its content.
fn sync_selection(window: &HistoryWindow) {
    let (index, changed) = with_history(|history| {
        let selected = history.list.selected();
        let changed = selected != history.shown;
        history.shown = selected;
        (history.list.selected_index(), changed)
    });
    window.set_selected(index.map_or(-1, |index| index as i32));
    let headers = index.map_or(0, |index| {
        let dates: Vec<[i32; 3]> = window
            .get_rows()
            .iter()
            .map(|row| [row.date_day, row.date_month, row.date_year])
            .collect();
        day_starts_through(&dates, index)
    });
    window.set_selected_headers(headers as i32);
    if changed {
        window.set_renaming(false);
        window.set_editing(false);
        window.set_confirm_delete(false);
        window.set_action_error(0);
        show_content(window);
        request_detail(window);
    }
}

/// Shows the selected row's content when it is known, otherwise asks the worker for it.
fn show_content(window: &HistoryWindow) {
    with_history(|history| {
        let Some(id) = history.shown else {
            clear_content(window);
            return;
        };
        match &history.content {
            Some((cached, content)) if *cached == id => set_content(window, content.as_ref()),
            _ => {
                clear_content(window);
                request_content(history, id);
            }
        }
    });
}

/// Clears the detail pane and asks the worker for the selected entry's detail. Every selection
/// change asks again: the worker answers only the newest, and `detail_arrived` drops the rest.
fn request_detail(window: &HistoryWindow) {
    clear_detail(window);
    with_history(|history| {
        if let Some(id) = history.shown {
            history.client.send(ClipboardCommand::Detail(id));
        }
    });
}

fn clear_detail(window: &HistoryWindow) {
    window.set_detail_kind(-1);
    window.set_detail_text(SharedString::default());
    window.set_detail_image(Image::default());
    window.set_detail_source(SharedString::default());
    window.set_detail_chars(0);
    window.set_detail_words(0);
}

/// Shows the detail of the selected entry; an answer for another entry is dropped.
fn detail_arrived(window: &HistoryWindow, id: i64, detail: Option<Detail>) {
    if with_history(|history| history.shown) != Some(id) {
        return;
    }
    let Some(detail) = detail else {
        return;
    };
    clear_detail(window);
    window.set_detail_source(source_name(detail.source.as_deref()).into());
    match detail.body {
        DetailBody::Text {
            head,
            truncated,
            chars,
            words,
        } => {
            let count = |value: usize| i32::try_from(value).unwrap_or(i32::MAX);
            window.set_detail_text(
                if truncated {
                    format!("{head}…")
                } else {
                    head
                }
                .into(),
            );
            window.set_detail_chars(count(chars));
            window.set_detail_words(count(words));
            window.set_detail_kind(0);
        }
        DetailBody::Image { image, .. } => {
            window.set_detail_image(rgba_image(&image));
            window.set_detail_kind(1);
        }
    }
}

/// Only one content request is on its way at a time; the newest selection is asked for
/// when it arrives.
fn request_content(history: &mut HistoryState, id: i64) {
    if history.requested.is_none() {
        history.requested = Some(id);
        history.client.send(ClipboardCommand::Content(id));
    }
}

/// Content that does not decrypt makes its row unreadable, so it can only be deleted.
fn content_arrived(window: &HistoryWindow, visible: bool, id: i64, content: Option<Content>) {
    let paste = with_history(|history| {
        history.requested = None;
        if !visible {
            return None;
        }
        if content.is_none()
            && let Some(index) = history.list.index_of(id)
            && let Some(mut row) = history.rows.row_data(index)
        {
            row.unreadable = true;
            history.rows.set_row_data(index, row);
        }
        history.content = Some((id, content));
        match history.shown {
            Some(shown) if shown == id => {
                set_content(
                    window,
                    history
                        .content
                        .as_ref()
                        .and_then(|(_, content)| content.as_ref()),
                );
            }
            Some(shown) => request_content(history, shown),
            None => {}
        }
        history
            .pick
            .take_if(|(pick, _)| *pick == id)
            .map(|(_, paste)| paste)
    });
    if let Some(paste) = paste {
        finish_pick(window, paste);
    }
}

fn clear_content(window: &HistoryWindow) {
    window.set_content_kind(-1);
    window.set_content_text(SharedString::default());
}

fn set_content(window: &HistoryWindow, content: Option<&Content>) {
    clear_content(window);
    match content {
        Some(Content::Text(text)) => {
            window.set_content_text(text.as_str().into());
            window.set_content_kind(0);
        }
        Some(Content::Image { .. }) => window.set_content_kind(1),
        None => window.set_content_kind(2),
    }
}

/// Copies the row (and pastes when the setting and `alternate` say so), once its content
/// is known.
fn pick(window: &HistoryWindow, index: i32, alternate: bool) {
    if let Ok(index) = usize::try_from(index) {
        with_history(|history| history.list.select_index(index));
    }
    sync_selection(window);
    let paste = with_app(|app| app.settings.clipboard.on_pick == OnPick::CopyAndPaste) != alternate;
    let ready = with_history(|history| {
        let Some(id) = history.shown else {
            return false;
        };
        if matches!(&history.content, Some((cached, _)) if *cached == id) {
            return true;
        }
        history.pick = Some((id, paste));
        request_content(history, id);
        false
    });
    if ready {
        finish_pick(window, paste);
    }
}

/// Writes the shown content to the clipboard. On success the history closes and, for
/// paste, the window that had the focus gets it back with Ctrl+V.
fn finish_pick(window: &HistoryWindow, paste: bool) {
    let written = with_history(|history| match &history.content {
        Some((id, Some(content))) if history.shown == Some(*id) => Some((
            write_content(content),
            matches!(content, Content::Image { .. }),
        )),
        _ => None,
    });
    match written {
        Some((Ok(()), image)) => {
            hide_history(window);
            if paste {
                paste_into(with_app(|app| app.paste_target));
            } else {
                hud::show(if image {
                    hud::Message::ImageCopied
                } else {
                    hud::Message::Copied
                });
            }
        }
        Some((Err(_), _)) => window.set_action_error(2),
        None => {}
    }
}

fn write_content(content: &Content) -> io::Result<()> {
    match content {
        Content::Text(text) => write_text(text),
        Content::Image { png, .. } => {
            let image =
                decode_png(png).ok_or_else(|| io::Error::other("the image does not decode"))?;
            write_image(&rgba_to_dib(&image), png)
        }
    }
}

fn edit_refused(window: &HistoryWindow, id: i64, error: EditError) {
    let pending = with_history(|history| history.edit.take_if(|(edit, _)| *edit == id).is_some());
    if !pending {
        return;
    }
    if error == EditError::TooLarge {
        window.set_action_error(1);
    } else {
        window.set_editing(false);
    }
}
