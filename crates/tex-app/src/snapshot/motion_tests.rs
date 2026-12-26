use std::cell::Cell;
use std::ops::Range;

use slint::platform::{Key, PointerEventButton};

use super::*;
use crate::ReaderWindow;

const MOTION: [u32; 2] = [80, 120];

thread_local! {
    static NOW: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

/// A platform whose clock only moves when a test says so.
struct Stepped;

impl Platform for Stepped {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Capture.create_window_adapter()
    }

    fn duration_since_start(&self) -> Duration {
        NOW.get()
    }
}

fn start() {
    NOW.set(Duration::ZERO);
    slint::platform::set_platform(Box::new(Stepped)).unwrap();
    app::apply_language(Language::PtBr);
}

type Pixels = Vec<[u8; 4]>;

fn differ(a: &Pixels, b: &Pixels) -> usize {
    a.iter().zip(b).filter(|(a, b)| a != b).count()
}

fn bounds(a: &Pixels, b: &Pixels, width: usize) -> String {
    let hits: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
    match (hits.iter().min(), hits.iter().max()) {
        (Some(&low), Some(&high)) => format!("rows {}..{}", low / width, high / width),
        _ => "none".into(),
    }
}

/// A window shown at a size and drawn at chosen moments of the test clock.
struct Stage<C: ComponentHandle> {
    ui: C,
    window: Rc<MinimalSoftwareWindow>,
    pixels: Vec<PremultipliedRgbaColor>,
    width: usize,
    // The part of the window the checks look at: columns and rows.
    region: (Range<usize>, Range<usize>),
    base: u64,
}

impl<C: ComponentHandle> Stage<C> {
    fn open(
        ui: C,
        size: impl FnOnce(&C) -> (f32, f32),
        region: impl FnOnce(usize, usize) -> (Range<usize>, Range<usize>),
    ) -> Self {
        let window = LAST.with_borrow(Clone::clone).unwrap();
        let base = (NOW.get().as_millis() as u64 / 10_000 + 1) * 10_000;
        NOW.set(Duration::from_millis(base));
        slint::platform::update_timers_and_animations();
        ui.show().unwrap();
        let size = size(&ui);
        ui.window()
            .set_size(slint::LogicalSize::new(size.0, size.1));
        ui.window()
            .dispatch_event(WindowEvent::WindowActiveChanged(true));
        let physical = ui.window().size();
        let (width, height) = (physical.width as usize, physical.height as usize);
        Stage {
            ui,
            window,
            pixels: vec![PremultipliedRgbaColor::default(); width * height],
            width,
            region: region(width, height),
            base,
        }
    }

    /// Moves the clock to `ms` and draws what changed.
    fn at(&mut self, ms: u64) -> Pixels {
        NOW.set(Duration::from_millis(self.base + ms));
        slint::platform::update_timers_and_animations();
        let (pixels, width) = (&mut self.pixels, self.width);
        self.window.draw_if_needed(|renderer| {
            pixels.fill(PremultipliedRgbaColor::default());
            renderer.render(pixels, width);
        });
        let (columns, rows) = self.region.clone();
        let (pixels, width) = (&self.pixels, self.width);
        rows.flat_map(|y| columns.clone().map(move |x| y * width + x))
            .map(|at| {
                let p = pixels[at];
                [p.red, p.green, p.blue, p.alpha]
            })
            .collect()
    }

    fn press(&self, key: Key) {
        let text: SharedString = key.into();
        self.ui
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        self.ui
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    }
}

fn open_popup(popup: Popup, design: &Design, dark: bool, motion: [u32; 2]) -> Stage<Popup> {
    crate::apply_design(
        &popup.global::<Tokens>(),
        &popup.global::<Artwork>(),
        design,
        dark,
        motion,
    );
    let stage = Stage::open(
        popup,
        |popup| (POPUP_WIDTH, popup.get_content_height()),
        |width, height| (0..width, 140..height - 50),
    );
    stage.ui.invoke_restore();
    stage
}

fn open_history(window: HistoryWindow, design: &Design, dark: bool) -> Stage<HistoryWindow> {
    crate::apply_design(
        &window.global::<Tokens>(),
        &window.global::<Artwork>(),
        design,
        dark,
        MOTION,
    );
    let stage = Stage::open(
        window,
        |_| (HISTORY_WIDTH, HISTORY_HEIGHT),
        |_, height| (0..360, 0..height),
    );
    stage.ui.set_renaming(true);
    stage.ui.set_renaming(false);
    stage
}

/// A list whose arrow-key move from `from` to `to` slides the selection, and whose other ways
/// of getting there do not.
struct Case<C: ComponentHandle> {
    name: &'static str,
    build: Box<dyn Fn() -> Stage<C>>,
    set: fn(&C, i32),
    from: i32,
    to: i32,
}

fn check_selection<C: ComponentHandle>(case: &Case<C>) {
    let name = case.name;
    let mut fresh = (case.build)();
    (case.set)(&fresh.ui, case.to);
    let landed = fresh.at(0);

    let mut stage = (case.build)();
    (case.set)(&stage.ui, case.from);
    let before = stage.at(0);
    assert!(
        differ(&before, &landed) > 0,
        "{name}: the two selections look the same"
    );

    let before = stage.at(1000);
    stage.press(Key::DownArrow);
    (case.set)(&stage.ui, case.to);
    let start = stage.at(1000);
    let middle = stage.at(1040);
    let end = stage.at(2000);
    assert_eq!(
        differ(&start, &before),
        0,
        "{name}: the rect moved before time passed ({})",
        bounds(&start, &before, stage.region.0.len())
    );
    assert!(
        differ(&middle, &before) > 0,
        "{name}: nothing moved in the middle"
    );
    assert!(
        differ(&middle, &end) > 0,
        "{name}: the rect was already there in the middle"
    );
    assert_eq!(
        differ(&end, &landed),
        0,
        "{name}: the rect did not land on the row"
    );

    let mut mouse = (case.build)();
    (case.set)(&mouse.ui, case.from);
    mouse.at(0);
    (case.set)(&mouse.ui, case.to);
    assert_eq!(
        differ(&mouse.at(0), &landed),
        0,
        "{name}: a move without the keyboard was not instant"
    );

    let mut empty = (case.build)();
    (case.set)(&empty.ui, -1);
    empty.at(0);
    empty.press(Key::DownArrow);
    (case.set)(&empty.ui, case.to);
    assert_eq!(
        differ(&empty.at(0), &landed),
        0,
        "{name}: coming from no selection was not instant"
    );
}

type PopupBuilder = fn(&Design, bool) -> Result<Popup, Box<dyn Error>>;

fn popup_case(
    name: &'static str,
    design: &'static Design,
    dark: bool,
    build: PopupBuilder,
    from: i32,
    to: i32,
) -> Case<Popup> {
    Case {
        name,
        build: Box::new(move || open_popup(build(design, dark).unwrap(), design, dark, MOTION)),
        set: |popup, index| {
            if popup.get_mask_mode() {
                popup.set_answer_selected(false);
            }
            popup.set_selected(index);
        },
        from,
        to,
    }
}

#[test]
fn the_selection_of_the_popup_lands_on_the_selected_row() {
    start();
    for &design in theme::DESIGNS {
        for dark in [false, true] {
            check_selection(&popup_case("search", design, dark, search_popup, 4, 5));
            check_selection(&popup_case(
                "search, past a header",
                design,
                dark,
                search_popup,
                7,
                9,
            ));
            check_selection(&popup_case("home", design, dark, home_popup, 1, 2));
            check_selection(&popup_case(
                "home, past a header",
                design,
                dark,
                home_popup,
                2,
                4,
            ));
            check_selection(&popup_case(
                "generators",
                design,
                dark,
                |d, k| generator_popup(d, k, ""),
                1,
                3,
            ));
            check_selection(&popup_case(
                "generators, past a header",
                design,
                dark,
                |d, k| generator_popup(d, k, "cpf 3"),
                0,
                2,
            ));
        }
    }
}

#[test]
fn the_selection_of_the_history_lands_on_the_selected_row() {
    start();
    for &design in theme::DESIGNS {
        for dark in [false, true] {
            check_selection(&Case {
                name: "history",
                build: Box::new(move || {
                    open_history(history_window(design, dark).unwrap(), design, dark)
                }),
                set: |window, index| window.set_selected(index),
                from: 1,
                to: 5,
            });
            check_selection(&Case {
                name: "history, next row",
                build: Box::new(move || {
                    open_history(history_window(design, dark).unwrap(), design, dark)
                }),
                set: |window, index| window.set_selected(index),
                from: 2,
                to: 3,
            });
        }
    }
}

fn long_list(design: &Design, dark: bool) -> Result<Popup, Box<dyn Error>> {
    let popup = search_popup(design, dark)?;
    let rows: Vec<Row> = (0..30)
        .map(|index| {
            item(
                &format!("arquivo-{index:02}.txt"),
                "C:\\Users\\ana\\Documents",
                false,
                false,
            )
        })
        .collect();
    popup.set_rows(result_model(&rows, &[], &[]));
    popup.set_selected(0);
    Ok(popup)
}

#[test]
fn a_held_key_ends_on_the_row_within_one_animation() {
    start();
    for &design in theme::DESIGNS {
        let open = || open_popup(long_list(design, false).unwrap(), design, false, MOTION);
        let mut fresh = open();
        fresh.ui.set_selected(8);
        let landed = fresh.at(0);

        let mut stage = open();
        stage.at(0);
        for step in 1..=8 {
            stage.press(Key::DownArrow);
            stage.ui.set_selected(step);
            stage.at(33 * u64::from(step as u32));
        }
        let last = 33 * 8;
        let behind = stage.at(last + 40);
        assert!(
            differ(&behind, &landed) > 0,
            "the rect was not behind the key"
        );
        assert_eq!(differ(&stage.at(last + 80), &landed), 0);
    }
}

#[test]
fn a_move_that_scrolls_does_not_slide() {
    start();
    for &design in theme::DESIGNS {
        let mut stage = open_popup(long_list(design, false).unwrap(), design, false, MOTION);
        stage.ui.set_selected(8);
        stage.at(0);
        let before = stage.at(1000);
        stage.press(Key::DownArrow);
        stage.press(Key::DownArrow);
        stage.press(Key::DownArrow);
        stage.ui.set_selected(11);
        let first = stage.at(1000);
        assert!(differ(&first, &before) > 0, "the list did not scroll");
        assert_eq!(
            differ(&stage.at(1040), &first),
            0,
            "the rect slid while scrolling"
        );
        assert_eq!(
            differ(&stage.at(2000), &first),
            0,
            "the rect slid while scrolling"
        );

        let mut jumped = open_popup(long_list(design, false).unwrap(), design, false, MOTION);
        jumped.at(0);
        jumped.ui.set_selected(11);
        assert_eq!(
            differ(&jumped.at(0), &first),
            0,
            "the rect is not on the scrolled row"
        );
    }
}

#[test]
fn the_list_and_the_footer_fade_in_when_the_popup_opens() {
    start();
    for motion in [MOTION, NO_MOTION] {
        let popup = search_popup(theme::DESIGNS[0], false).unwrap();
        popup.set_entering(true);
        let mut stage = open_popup(popup, theme::DESIGNS[0], false, motion);
        let _ = stage.ui.get_enter_alpha();
        stage.ui.set_entering(false);
        let first = stage.at(0);
        let alpha = stage.ui.get_enter_alpha();
        if motion == NO_MOTION {
            assert_eq!(alpha, 1.0);
            continue;
        }
        assert_eq!(alpha, 0.0, "the list should start hidden");
        let middle = stage.at(40);
        let half = stage.ui.get_enter_alpha();
        assert!(half > 0.0 && half < 1.0, "alpha {half} is not mid-way");
        let end = stage.at(200);
        assert_eq!(stage.ui.get_enter_alpha(), 1.0);
        assert!(differ(&first, &middle) > 0 && differ(&middle, &end) > 0);

        let landed = {
            let mut fresh = open_popup(
                search_popup(theme::DESIGNS[0], false).unwrap(),
                theme::DESIGNS[0],
                false,
                motion,
            );
            fresh.at(0)
        };
        assert_eq!(differ(&end, &landed), 0);
    }
}

fn tabs_of(design: &Design) -> Stage<Popup> {
    let mut stage = open_popup(search_popup(design, false).unwrap(), design, false, MOTION);
    stage.region = (0..POPUP_WIDTH as usize, 90..140);
    stage
}

#[test]
fn the_active_tab_glides_only_when_it_changes() {
    start();
    let glass = theme::DESIGNS[1];
    let mut fresh = tabs_of(glass);
    fresh.ui.set_filter(2);
    let landed = fresh.at(0);

    let mut stage = tabs_of(glass);
    stage.ui.set_filter(1);
    let before = stage.at(0);
    stage.ui.set_filter(2);
    let start = stage.at(0);
    assert_eq!(differ(&start, &before), 0, "the pill jumped");
    let middle = stage.at(60);
    assert!(differ(&middle, &before) > 0 && differ(&middle, &landed) > 0);
    assert_eq!(
        differ(&stage.at(500), &landed),
        0,
        "the pill missed the tab"
    );

    let mut counts = tabs_of(glass);
    counts.ui.set_filter(2);
    counts.ui.set_apps_count(2);
    counts.at(0);
    counts.at(500);
    counts.ui.set_apps_count(1234);
    let resized = counts.at(500);
    let mut fresh = tabs_of(glass);
    fresh.ui.set_filter(2);
    fresh.ui.set_apps_count(1234);
    assert_eq!(
        differ(&resized, &fresh.at(0)),
        0,
        "the pill glided after the counts changed the widths"
    );
}

#[test]
fn the_panel_fades_its_veil_and_rises_its_card() {
    start();
    for &design in theme::DESIGNS {
        let open = || open_popup(actions_popup(design, false).unwrap(), design, false, MOTION);
        let mut still = open_popup(
            actions_popup(design, false).unwrap(),
            design,
            false,
            NO_MOTION,
        );
        still.ui.set_panel_open(true);
        still.at(0);
        let landed = still.at(1000);

        let mut stage = open();
        let closed = stage.at(0);
        stage.ui.set_panel_open(true);
        let first = stage.at(0);
        assert!(differ(&first, &closed) > 0, "the panel did not open");
        let middle = stage.at(60);
        assert!(differ(&middle, &first) > 0 && differ(&middle, &landed) > 0);
        assert_eq!(differ(&stage.at(1000), &landed), 0);

        stage.at(2000);
        stage.ui.set_panel_open(false);
        assert_eq!(
            differ(&stage.at(2000), &closed),
            0,
            "closing was not instant"
        );
    }
}

#[test]
fn a_toast_slides_and_fades_in_only_when_it_appears() {
    start();
    for &design in theme::DESIGNS {
        let footer = |popup: Stage<Popup>| {
            let mut stage = popup;
            stage.region = (
                0..POPUP_WIDTH as usize,
                340..stage.pixels.len() / stage.width,
            );
            stage
        };
        let mut still = footer(open_popup(
            search_popup(design, false).unwrap(),
            design,
            false,
            NO_MOTION,
        ));
        still.at(0);
        still.ui.invoke_show_toast(0);
        still.at(0);
        let landed = still.at(1000);

        let mut stage = footer(open_popup(
            search_popup(design, false).unwrap(),
            design,
            false,
            MOTION,
        ));
        let quiet = stage.at(0);
        stage.ui.invoke_show_toast(0);
        let first = stage.at(0);
        let middle = stage.at(60);
        assert!(differ(&first, &quiet) > 0, "the toast did not show");
        assert!(differ(&middle, &first) > 0 && differ(&middle, &landed) > 0);
        assert_eq!(differ(&stage.at(1000), &landed), 0);

        stage.ui.invoke_show_toast(1);
        let again = stage.at(1000);
        let later = stage.at(1060);
        assert!(differ(&later, &again) > 0, "a second toast did not animate");
    }
}

#[test]
fn a_button_changes_its_color_on_hover_over_a_short_time() {
    start();
    for &design in theme::DESIGNS {
        let hover = |stage: &Stage<Popup>| {
            let y = stage.pixels.len() / stage.width;
            stage.ui.window().dispatch_event(WindowEvent::PointerMoved {
                position: slint::LogicalPosition::new(POPUP_WIDTH - 60.0, y as f32 - 21.0),
            });
        };
        let bar = |mut stage: Stage<Popup>| {
            let height = stage.pixels.len() / stage.width;
            stage.region = (0..POPUP_WIDTH as usize, height - 42..height);
            stage
        };
        let mut still = bar(open_popup(
            search_popup(design, false).unwrap(),
            design,
            false,
            NO_MOTION,
        ));
        still.at(0);
        hover(&still);
        let landed = still.at(0);

        let mut stage = bar(open_popup(
            search_popup(design, false).unwrap(),
            design,
            false,
            MOTION,
        ));
        let resting = stage.at(0);
        hover(&stage);
        let first = stage.at(0);
        let middle = stage.at(40);
        let end = stage.at(300);
        assert!(differ(&landed, &resting) > 0, "the hover shows nothing");
        assert_eq!(
            differ(&first, &resting),
            0,
            "the hover color was not eased in"
        );
        assert!(differ(&middle, &first) > 0 && differ(&middle, &end) > 0);
        assert_eq!(differ(&end, &landed), 0);
        let between = |channel: usize, at: usize| {
            let (a, b) = (first[at][channel], end[at][channel]);
            (a.min(b).saturating_sub(3)..=a.max(b).saturating_add(3)).contains(&middle[at][channel])
        };
        let bad: Vec<_> = (0..middle.len())
            .filter(|&at| !(0..3).all(|channel| between(channel, at)))
            .map(|at| (at, first[at], middle[at], end[at]))
            .take(5)
            .collect();
        assert!(
            bad.is_empty(),
            "the color went outside its two ends: {bad:?}"
        );
    }
}

#[test]
fn the_history_fades_in_when_it_opens() {
    start();
    let design = theme::DESIGNS[1];
    let window = history_window(design, false).unwrap();
    window.set_entering(true);
    let mut stage = open_history(window, design, false);
    let _ = stage.ui.get_enter_alpha();
    stage.ui.set_entering(false);
    let first = stage.at(0);
    assert_eq!(stage.ui.get_enter_alpha(), 0.0);
    let middle = stage.at(40);
    let half = stage.ui.get_enter_alpha();
    assert!(half > 0.0 && half < 1.0, "alpha {half} is not mid-way");
    let end = stage.at(200);
    assert_eq!(stage.ui.get_enter_alpha(), 1.0);
    assert!(differ(&first, &middle) > 0 && differ(&middle, &end) > 0);
}

fn strip(mut stage: Stage<Popup>, columns: Range<usize>) -> Stage<Popup> {
    let height = stage.pixels.len() / stage.width;
    stage.region = (columns, 140..height - 50);
    stage
}

#[test]
fn an_armed_row_turns_from_the_selection_to_the_warning_color() {
    start();
    for &design in theme::DESIGNS {
        for dark in [false, true] {
            let open = |motion| {
                strip(
                    open_popup(armed_popup(design, dark).unwrap(), design, dark, motion),
                    684..689,
                )
            };
            let armed = crate::sys_cmd::Command::ShutDown.index();
            let mut still = open(NO_MOTION);
            let resting = still.at(0);
            still.ui.set_armed_cmd(armed);
            still.at(0);
            let landed = still.at(1000);
            assert!(differ(&resting, &landed) > 0, "arming shows nothing");

            let mut stage = open(MOTION);
            stage.at(0);
            let before = stage.at(1000);
            assert_eq!(differ(&before, &resting), 0);
            stage.ui.set_armed_cmd(armed);
            let first = stage.at(1000);
            assert_eq!(
                differ(&first, &before),
                0,
                "the row jumped, {:?} {dark} ({})",
                design.id,
                bounds(&first, &before, stage.region.0.len())
            );
            let middle = stage.at(1060);
            assert!(differ(&middle, &first) > 0 && differ(&middle, &landed) > 0);
            assert_eq!(differ(&stage.at(2000), &landed), 0);

            stage.ui.set_armed_cmd(-1);
            assert_eq!(
                differ(&stage.at(2000), &before),
                0,
                "disarming was not instant"
            );
        }
    }
}

#[test]
fn a_window_icon_grows_to_its_part_when_a_key_lands_on_the_row() {
    start();
    let rows = with_commands(Vec::new(), "janela", false, Available::all(true));
    let paths = item_paths(&rows);
    let (from, to) = (paths[1] as i32, paths[3] as i32);
    for &design in theme::DESIGNS {
        for dark in [false, true] {
            let open = || {
                strip(
                    open_popup(window_popup(design, dark).unwrap(), design, dark, MOTION),
                    16..48,
                )
            };
            let mut fresh = open();
            fresh.ui.set_selected(to);
            let landed = fresh.at(0);

            let mut stage = open();
            stage.ui.set_selected(from);
            stage.at(0);
            stage.at(1000);
            stage.press(Key::DownArrow);
            stage.ui.set_selected(to);
            let first = stage.at(1000);
            let middle = stage.at(1040);
            let end = stage.at(2000);
            assert!(differ(&first, &landed) > 0, "the icon started on its part");
            assert!(differ(&middle, &first) > 0 && differ(&middle, &end) > 0);
            assert_eq!(differ(&end, &landed), 0, "the icon did not settle");

            let mut mouse = open();
            mouse.ui.set_selected(from);
            mouse.at(0);
            mouse.ui.set_selected(to);
            assert_eq!(
                differ(&mouse.at(0), &landed),
                0,
                "a move without the keyboard animated the icon"
            );

            let mut held = open();
            held.ui.set_selected(from);
            held.at(0);
            held.at(1000);
            for step in 0..3 {
                held.press(Key::DownArrow);
                held.ui.set_selected(from + 1 + step);
                held.at(1000 + 33 * u64::from(step as u32));
            }
            held.press(Key::DownArrow);
            held.ui.set_selected(to + 1);
            held.at(1100);
            held.ui.set_selected(to);
            held.at(1100);
            assert_eq!(differ(&held.at(2000), &landed), 0);
        }
    }
}

fn images_history(design: &'static Design, dark: bool) -> Box<dyn Fn() -> Stage<HistoryWindow>> {
    Box::new(move || open_history(history_images_window(design, dark).unwrap(), design, dark))
}

#[test]
fn the_selection_of_the_image_grid_slides_between_cells() {
    start();
    for &design in theme::DESIGNS {
        for dark in [false, true] {
            for (name, from, to) in [
                ("grid, next cell", 2, 3),
                ("grid, diagonal", 3, 5),
                ("grid, with a star", 1, 5),
            ] {
                check_selection(&Case {
                    name,
                    build: images_history(design, dark),
                    set: |window, index| window.set_selected(index),
                    from,
                    to,
                });
            }
        }
    }
}

/// Tall enough to show the appearance section, which is not at the top.
const ALL_OF_GENERAL: f32 = 1300.0;

fn open_settings(
    window: SettingsWindow,
    design: &Design,
    dark: bool,
    motion: [u32; 2],
) -> Stage<SettingsWindow> {
    crate::apply_design(
        &window.global::<Tokens>(),
        &window.global::<Artwork>(),
        design,
        dark,
        motion,
    );
    Stage::open(
        window,
        |_| (SETTINGS_WIDTH, ALL_OF_GENERAL),
        |width, height| (0..width, 0..height),
    )
}

/// Checks that `change` moves a settings window to the same picture as a fresh one made with
/// `still`, over a short time and without a jump.
fn check_settings_change(
    name: &str,
    design: &Design,
    dark: bool,
    change: fn(&SettingsWindow),
    jumps: bool,
) {
    let window = || settings_window(design, dark).unwrap();
    let mut still = {
        let window = window();
        change(&window);
        open_settings(window, design, dark, NO_MOTION)
    };
    still.at(0);
    let landed = still.at(1000);

    let mut stage = open_settings(window(), design, dark, MOTION);
    stage.at(0);
    let before = stage.at(1000);
    assert!(
        differ(&before, &landed) > 0,
        "{name}: the change shows nothing"
    );
    change(&stage.ui);
    let first = stage.at(1000);
    if !jumps {
        assert_eq!(
            differ(&first, &before),
            0,
            "{name}: jumped ({})",
            bounds(&first, &before, stage.region.0.len())
        );
    }
    let middle = stage.at(1040);
    assert!(
        differ(&middle, &first) > 0 && differ(&middle, &landed) > 0,
        "{name}: nothing moved in the middle"
    );
    assert_eq!(differ(&stage.at(2000), &landed), 0, "{name}: did not land");
}

#[test]
fn the_segmented_control_and_the_option_cards_change_color_over_a_short_time() {
    start();
    for &design in theme::DESIGNS {
        for dark in [false, true] {
            check_settings_change(
                "segmented",
                design,
                dark,
                |window| window.set_theme(3 - window.get_theme()),
                false,
            );
            check_settings_change(
                "option card",
                design,
                dark,
                |window| window.set_design(1 - window.get_design()),
                false,
            );
        }
    }
}

#[test]
fn the_notice_fades_in_when_it_appears() {
    start();
    for &design in theme::DESIGNS {
        let still = {
            let window = settings_window(design, false).unwrap();
            window.set_save_error("disk full".into());
            let mut stage = open_settings(window, design, false, NO_MOTION);
            stage.at(0);
            stage.at(1000)
        };
        let mut stage = open_settings(
            settings_window(design, false).unwrap(),
            design,
            false,
            MOTION,
        );
        stage.at(0);
        stage.at(1000);
        stage.ui.set_save_error("disk full".into());
        let first = stage.at(1000);
        let middle = stage.at(1040);
        assert!(differ(&middle, &first) > 0 && differ(&middle, &still) > 0);
        assert_eq!(differ(&stage.at(2000), &still), 0);
    }
}

fn open_reader(window: ReaderWindow, design: &Design, motion: [u32; 2]) -> Stage<ReaderWindow> {
    window.set_scheme(scheme(false));
    crate::apply_design(
        &window.global::<Tokens>(),
        &window.global::<Artwork>(),
        design,
        false,
        motion,
    );
    window.set_state(1);
    window.set_file_name("notas.txt".into());
    window.set_window_focused(true);
    Stage::open(
        window,
        |_| (640.0, 480.0),
        |width, height| (0..width, 0..height),
    )
}

#[test]
fn the_reader_bars_fade_in_when_they_appear() {
    start();
    type Change = fn(&ReaderWindow);
    let changes: [(&str, Change); 2] = [
        ("banner", |window| window.set_banner(2)),
        ("find bar", |window| window.set_searching(true)),
    ];
    for &design in theme::DESIGNS {
        for (name, change) in changes {
            let still = {
                let window = ReaderWindow::new().unwrap();
                change(&window);
                let mut stage = open_reader(window, design, NO_MOTION);
                stage.at(0);
                stage.at(1000)
            };
            let mut stage = open_reader(ReaderWindow::new().unwrap(), design, MOTION);
            stage.at(0);
            stage.at(1000);
            change(&stage.ui);
            let first = stage.at(1000);
            let middle = stage.at(1060);
            assert!(
                differ(&middle, &first) > 0 && differ(&middle, &still) > 0,
                "{name}: it did not fade"
            );
            assert_eq!(differ(&stage.at(2000), &still), 0, "{name}: not settled");
        }
    }
}

#[test]
fn the_keyboard_moves_through_the_settings_and_esc_clears_the_filter_first() {
    start();
    let design = theme::DESIGNS[0];
    let mut stage = open_settings(
        settings_window(design, false).unwrap(),
        design,
        false,
        NO_MOTION,
    );
    let closed = Rc::new(Cell::new(0));
    stage.ui.on_close_window({
        let closed = closed.clone();
        move || closed.set(closed.get() + 1)
    });
    stage.ui.invoke_take_focus();
    stage.at(0);

    let control: SharedString = Key::Control.into();
    stage.ui.window().dispatch_event(WindowEvent::KeyPressed {
        text: control.clone(),
    });
    let mut seen = Vec::new();
    for step in 1..=7 {
        stage.press(Key::Tab);
        stage.at(step * 10);
        seen.push(stage.ui.get_current_tab());
    }
    stage
        .ui
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text: control });
    assert_eq!(seen, [1, 2, 3, 4, 5, 6, 0]);

    let mut seen = Vec::new();
    for step in 1..=7 {
        stage.press(Key::DownArrow);
        stage.at(100 + step * 10);
        seen.push(stage.ui.get_current_tab());
        assert!(stage.ui.get_arrows_switch(), "{step}");
    }
    assert_eq!(seen, [1, 2, 3, 4, 5, 6, 0]);
    stage.press(Key::Tab);
    stage.press(Key::Tab);
    stage.at(175);
    assert!(!stage.ui.get_arrows_switch());
    stage.ui.invoke_take_focus();
    stage.at(180);
    assert!(stage.ui.get_arrows_switch());

    let click = |stage: &Stage<SettingsWindow>| {
        let position = slint::LogicalPosition::new(60.0, 36.0 + 14.0 + 3.5 * 38.0);
        let button = PointerEventButton::Left;
        for event in [
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            stage.ui.window().dispatch_event(event);
        }
    };
    stage.ui.set_catalog_open(CatalogOpen {
        system: true,
        ..CatalogOpen::default()
    });
    click(&stage);
    stage.at(200);
    stage.press(Key::UpArrow);
    stage.at(210);
    assert_eq!(stage.ui.get_current_tab(), 3);
    assert!(!stage.ui.get_arrows_switch());
    stage.ui.set_catalog_open(CatalogOpen::default());
    for (step, tab) in [(Key::UpArrow, 2), (Key::DownArrow, 3)]
        .into_iter()
        .enumerate()
    {
        stage.press(tab.0);
        stage.at(220 + step as u64 * 2);
        assert_eq!(stage.ui.get_current_tab(), tab.1);
        assert!(stage.ui.get_arrows_switch());
    }
    click(&stage);
    stage.at(226);

    for letter in ["d", "e"] {
        for event in [
            WindowEvent::KeyPressed {
                text: letter.into(),
            },
            WindowEvent::KeyReleased {
                text: letter.into(),
            },
        ] {
            stage.ui.window().dispatch_event(event);
        }
    }
    assert_eq!(stage.ui.get_catalog_filter(), "de");
    stage.press(Key::DownArrow);
    stage.at(230);
    assert_eq!(stage.ui.get_current_tab(), 3);
    stage.press(Key::Escape);
    assert_eq!(stage.ui.get_catalog_filter(), "");
    assert_eq!(closed.get(), 0);
    stage.press(Key::Escape);
    assert_eq!(closed.get(), 1);
}

#[test]
fn a_new_list_scrolls_to_a_selected_row_below_the_commands() {
    start();
    let design = theme::DESIGNS[0];
    let fresh = |more| partial_popup(design, false, more).unwrap();
    let expected = open_popup(fresh(8), design, false, NO_MOTION).at(1000);
    let top = open_popup(fresh(0), design, false, NO_MOTION).at(1000);
    assert!(differ(&expected, &top) > 0);

    let mut stage = open_popup(fresh(0), design, false, NO_MOTION);
    stage.at(0);
    for (step, more) in [8, 8, 0, 8].into_iter().enumerate() {
        let next = fresh(more);
        stage.ui.set_rows(next.get_rows());
        stage.ui.set_selected(next.get_selected());
        let landed = stage.at(100 * (step as u64 + 1));
        let expected = if more == 8 { &expected } else { &top };
        assert_eq!(differ(&landed, expected), 0, "step {step}");
    }
}
