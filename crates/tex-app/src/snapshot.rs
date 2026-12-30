use std::cell::RefCell;
use std::error::Error;
use std::path::Path;
use std::rc::Rc;
use std::thread::sleep;
use std::time::Duration;

use slint::language::ColorScheme;
use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use tex_clipboard::{Rgba, encode_png};
use tex_platform::{BinInfo, LocalTime};
use tex_snip::{Picture, Rect};

use crate::catalog::Available;
use crate::editor::Tool;
use crate::editor_client;
use crate::favorites::Favorite;
use crate::history::{day_starts_through, size_parts, when_parts};
use crate::placement::{HISTORY_WIDTH, POPUP_WIDTH};
use crate::results::{
    Row, browse_rows, file_icon, header_counts, home_rows, initial_selection, readable, short_path,
    with_commands,
};
use crate::settings::{DEFAULT_HISTORY_HOTKEY, DEFAULT_HOTKEY, Language, Settings};
use crate::shortcut::Shortcut;
use crate::theme::{self, Design};
use crate::{
    Artwork, CatalogOpen, DriveRow, HistoryRow, HistoryWindow, HudWindow, KitPreview, MaskCard,
    MaskRow, Popup, ResultRow, SettingsWindow, SnipBar, SnipCountdown, SnipEditor, SnipPreview,
    Tokens, actions, app, gen_cmd, hud, mask_cmd, rgba_image,
};

const HISTORY_HEIGHT: f32 = 560.0;
const SETTINGS_WIDTH: f32 = 880.0;
const SETTINGS_HEIGHT: f32 = 690.0;
/// The smallest the settings window gets, the same as its `min-width` and `min-height`.
const SETTINGS_MIN: (f32, f32) = (720.0, 560.0);
/// The smallest width, tall enough for a whole section of the settings without scrolling.
const SETTINGS_FULL: (f32, f32) = (720.0, 2800.0);
/// The snapshots draw with the animations off so the images do not depend on timing.
const NO_MOTION: [u32; 2] = [0, 0];
const ROUNDS: usize = 4;
const ROUND_WAIT: Duration = Duration::from_millis(100);

thread_local! {
    static LAST: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
}

struct Capture;

impl Platform for Capture {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        LAST.with_borrow_mut(|last| *last = Some(window.clone()));
        Ok(window)
    }
}

/// The shape a window is cut with, in physical pixels: a popup's tab above a rounded body, or the
/// rounded corners `shape_round_window` gives a plain window.
#[derive(Clone, Copy)]
enum Cut {
    Tabbed {
        tab_width: i32,
        tab_height: i32,
        tab_radius: i32,
        body_radius: i32,
    },
    Round {
        radius: i32,
    },
}

/// The same cut in logical pixels: a popup's tab size and radii, or a plain window's radius.
#[derive(Clone, Copy)]
enum CutSize {
    Tabbed(f32, f32, f32, f32),
    Round(f32),
}

type Screen = fn(&Design, bool) -> Result<Frame, Box<dyn Error>>;

struct Frame {
    width: u32,
    height: u32,
    pixels: Vec<PremultipliedRgbaColor>,
    cut: Option<Cut>,
}

/// Whether a pixel belongs to the region `shape_tabbed_window` gives a popup: the body
/// (rounded by `body_radius`, with a square top-left corner) joined to the tab above its
/// left side (rounded by `tab_radius`).
fn inside_region(x: i32, y: i32, width: i32, height: i32, cut: &Cut) -> bool {
    if let Cut::Round { radius } = *cut {
        return rounded(x, y, 0, 0, width + 1, height + 1, radius);
    }
    let Cut::Tabbed {
        tab_width,
        tab_height,
        tab_radius,
        body_radius,
    } = *cut
    else {
        return false;
    };
    let body = rounded(x, y, 0, tab_height, width + 1, height + 1, body_radius);
    let corner = x < body_radius + 1 && y >= tab_height && y < tab_height + body_radius + 1;
    let tab = rounded(
        x,
        y,
        0,
        0,
        tab_width + 1,
        tab_height + tab_radius * 2,
        tab_radius,
    );
    body || corner || tab
}

fn rounded(x: i32, y: i32, left: i32, top: i32, right: i32, bottom: i32, radius: i32) -> bool {
    if x < left || x >= right || y < top || y >= bottom {
        return false;
    }
    let radius = radius.min((right - left) / 2).min((bottom - top) / 2) as f32;
    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
    let nearest_x = px.clamp(left as f32 + radius, right as f32 - radius);
    let nearest_y = py.clamp(top as f32 + radius, bottom as f32 - radius);
    (px - nearest_x).powi(2) + (py - nearest_y).powi(2) <= radius * radius
}

/// Renders every screen of every design in both themes into `folder` as
/// `<design>-<claro|escuro>-<screen>.png`, without a service, a database or a network.
pub fn run(folder: &Path) -> Result<(), Box<dyn Error>> {
    std::fs::create_dir_all(folder)?;
    slint::platform::set_platform(Box::new(Capture))?;
    app::apply_language(Language::PtBr);
    let screens: &[(&str, Screen)] = &[
        ("popup-busca", search_screen),
        ("popup-vazio", empty_screen),
        ("popup-acoes", actions_screen),
        ("popup-inicio", home_screen),
        ("popup-mascara", mask_screen),
        ("popup-chip-vazio", chip_empty_screen),
        ("popup-chip", chip_screen),
        ("popup-janela", window_screen),
        ("popup-sistema", system_screen),
        ("popup-sistema-armado", armed_screen),
        ("popup-captura", capture_screen),
        ("popup-parcial", |design, dark| {
            partial_screen(design, dark, 0)
        }),
        ("popup-parcial-rolado", |design, dark| {
            partial_screen(design, dark, 8)
        }),
        ("popup-comandos", |design, dark| {
            browse_screen(design, dark, "")
        }),
        ("popup-comandos-filtro", |design, dark| {
            browse_screen(design, dark, "desl")
        }),
        ("popup-comandos-vazio", |design, dark| {
            browse_screen(design, dark, "xyz")
        }),
        ("historico", history_screen),
        ("historico-acoes", history_actions_screen),
        ("historico-imagens", history_images_screen),
        ("hud", |design, dark| {
            hud_screen(design, dark, hud::Message::Copied)
        }),
        ("hud-captura-falhou", |design, dark| {
            hud_screen(design, dark, hud::Message::CaptureFailed)
        }),
        ("config-geral", |design, dark| {
            settings_screen(design, dark, 0)
        }),
        ("config-busca", |design, dark| {
            settings_screen(design, dark, 1)
        }),
        ("config-clipboard", |design, dark| {
            settings_screen(design, dark, 2)
        }),
        ("config-comandos", |design, dark| {
            settings_screen(design, dark, 3)
        }),
        ("config-mascaras", |design, dark| {
            settings_screen(design, dark, 4)
        }),
        ("config-geradores", |design, dark| {
            settings_screen(design, dark, 5)
        }),
        ("config-internet", |design, dark| {
            settings_screen(design, dark, 6)
        }),
        ("config-comandos-aberto", |design, dark| {
            catalog_open_screen(design, dark, (SETTINGS_WIDTH, SETTINGS_HEIGHT))
        }),
        ("config-comandos-filtro", catalog_filter_screen),
        ("config-geral-min", |design, dark| {
            settings_sized(design, dark, 0, SETTINGS_MIN)
        }),
        ("config-comandos-min", |design, dark| {
            settings_sized(design, dark, 3, SETTINGS_MIN)
        }),
        ("config-mascaras-min", |design, dark| {
            settings_sized(design, dark, 4, SETTINGS_MIN)
        }),
        ("config-geral-inteira", |design, dark| {
            settings_sized(design, dark, 0, SETTINGS_FULL)
        }),
        ("config-busca-inteira", |design, dark| {
            settings_sized(design, dark, 1, SETTINGS_FULL)
        }),
        ("config-clipboard-inteira", |design, dark| {
            settings_sized(design, dark, 2, SETTINGS_FULL)
        }),
        ("config-comandos-inteira", |design, dark| {
            catalog_open_screen(design, dark, SETTINGS_FULL)
        }),
        ("kit-acoes", kit_screen),
    ];
    for design in theme::DESIGNS {
        for dark in [false, true] {
            for (name, build) in screens {
                let frame = build(design, dark)?;
                let file = format!(
                    "{}-{}-{name}.png",
                    design.id,
                    if dark { "escuro" } else { "claro" }
                );
                let path = folder.join(file);
                std::fs::write(&path, encode_png(&straight(&frame)))?;
                println!("{}", path.display());
            }
        }
    }
    let capture_screens: &[(&str, Screen)] = &[
        ("captura-barra", bar_screen),
        ("captura-contagem", countdown_screen),
        ("captura-miniatura", preview_screen),
        ("captura-miniatura-nao-salva", preview_not_saved_screen),
        ("editor", editor_screen),
        ("editor-recorte", editor_crop_screen),
        ("editor-fechar", editor_asking_screen),
        ("editor-min", editor_min_screen),
        ("editor-recorte-min", editor_crop_min_screen),
    ];
    for (language, suffix) in [(Language::PtBr, ""), (Language::En, "-en")] {
        app::apply_language(language);
        for design in theme::DESIGNS {
            for dark in [false, true] {
                for (name, build) in capture_screens {
                    let frame = build(design, dark)?;
                    let file = format!(
                        "{}-{}-{name}{suffix}.png",
                        design.id,
                        if dark { "escuro" } else { "claro" }
                    );
                    let path = folder.join(file);
                    std::fs::write(&path, encode_png(&straight(&frame)))?;
                    println!("{}", path.display());
                }
            }
        }
    }
    Ok(())
}

/// Converts the premultiplied pixels to straight RGBA, clearing what the window region cuts away.
fn straight(frame: &Frame) -> Rgba {
    let mut pixels = Vec::with_capacity(frame.pixels.len() * 4);
    for (index, pixel) in frame.pixels.iter().enumerate() {
        let (x, y) = (index as u32 % frame.width, index as u32 / frame.width);
        let inside = frame.cut.as_ref().is_none_or(|cut| {
            inside_region(
                x as i32,
                y as i32,
                frame.width as i32,
                frame.height as i32,
                cut,
            )
        });
        if !inside || pixel.alpha == 0 {
            pixels.extend([0, 0, 0, 0]);
            continue;
        }
        let alpha = u32::from(pixel.alpha);
        let unmultiply =
            |channel: u8| ((u32::from(channel) * 255 + alpha / 2) / alpha).min(255) as u8;
        pixels.extend([
            unmultiply(pixel.red),
            unmultiply(pixel.green),
            unmultiply(pixel.blue),
            pixel.alpha,
        ]);
    }
    Rgba {
        width: frame.width,
        height: frame.height,
        pixels,
    }
}

fn scheme(dark: bool) -> ColorScheme {
    if dark {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    }
}

macro_rules! themed {
    ($ui:expr, $design:expr, $dark:expr) => {{
        $ui.set_scheme(scheme($dark));
        crate::apply_design(
            &$ui.global::<Tokens>(),
            &$ui.global::<Artwork>(),
            $design,
            $dark,
            NO_MOTION,
        );
    }};
}

/// Shows `ui` in a software window of `size` logical pixels and draws it once its animations have settled.
fn render<C: ComponentHandle>(
    ui: &C,
    size: impl FnOnce() -> (f32, f32),
    cut: Option<CutSize>,
) -> Result<Frame, Box<dyn Error>> {
    ui.show()?;
    let size = size();
    ui.window()
        .set_size(slint::LogicalSize::new(size.0, size.1));
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let window = LAST
        .with_borrow(Clone::clone)
        .ok_or("the platform made no window")?;
    let size = ui.window().size();
    let (width, height) = (size.width, size.height);
    let mut pixels = vec![PremultipliedRgbaColor::default(); width as usize * height as usize];
    for round in 0..ROUNDS {
        if round > 0 {
            sleep(ROUND_WAIT);
        }
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|renderer| {
            pixels.fill(PremultipliedRgbaColor::default());
            renderer.render(&mut pixels, width as usize);
        });
    }
    let scale = ui.window().scale_factor();
    let cut = cut.map(|size| match size {
        CutSize::Tabbed(tab_width, tab_height, tab_radius, body_radius) => Cut::Tabbed {
            tab_width: crate::placement::physical(tab_width, scale),
            tab_height: crate::placement::physical(tab_height, scale),
            tab_radius: crate::placement::physical(tab_radius, scale),
            body_radius: crate::placement::physical(body_radius, scale),
        },
        CutSize::Round(radius) => Cut::Round {
            radius: crate::placement::physical(radius, scale),
        },
    });
    ui.hide()?;
    Ok(Frame {
        width,
        height,
        pixels,
        cut,
    })
}

fn popup_frame(popup: &Popup, design: &Design) -> Result<Frame, Box<dyn Error>> {
    let (tab_radius, body_radius) = design.cut_radii();
    let cut = CutSize::Tabbed(
        popup.get_tab_width(),
        popup.get_tab_height(),
        tab_radius,
        body_radius,
    );
    render(
        popup,
        || (POPUP_WIDTH, popup.get_content_height()),
        Some(cut),
    )
}

fn result_model(rows: &[Row], favorites: &[&str], suggested: &[bool]) -> ModelRc<ResultRow> {
    let model: Vec<ResultRow> = rows
        .iter()
        .zip(header_counts(rows))
        .enumerate()
        .map(|(index, (row, count))| match row {
            Row::Header(category) => crate::header_row(*category, count),
            Row::Command {
                command,
                name,
                hint,
                ..
            } => {
                let bin = BinInfo {
                    items: 23,
                    bytes: 1_288_490_189,
                };
                crate::command_row(*command, name, hint, Some(bin), ',')
            }
            Row::Item {
                name,
                folder,
                path,
                is_dir,
                is_app,
            } => ResultRow {
                title: name.as_str().into(),
                folder: folder.as_str().into(),
                short_folder: short_path(folder).into(),
                path: path.as_str().into(),
                is_dir: *is_dir,
                is_app: *is_app,
                readable: readable(name, *is_dir, *is_app, &[]),
                file_icon: file_icon(name).index(),
                favorite: favorites.contains(&path.as_str()),
                suggested: suggested.get(index).copied().unwrap_or(false),
                tag: crate::result_tag(*is_app, path),
                ..crate::blank_row()
            },
        })
        .collect();
    ModelRc::new(VecModel::from(model))
}

fn item(name: &str, folder: &str, is_dir: bool, is_app: bool) -> Row {
    Row::Item {
        name: name.into(),
        folder: folder.into(),
        path: format!("{folder}\\{name}"),
        is_dir,
        is_app,
    }
}

fn item_paths(rows: &[Row]) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter_map(|(index, row)| row.is_item().then_some(index))
        .collect()
}

fn footer_status(popup: &Popup) {
    popup.set_status_ready_letters("C: D:".into());
    popup.set_status_ready_total("1.482.903".into());
}

fn search_popup(design: &Design, dark: bool) -> Result<Popup, Box<dyn Error>> {
    let popup = Popup::new()?;
    themed!(popup, design, dark);
    let documents = "C:\\Users\\ana\\Documents";
    let start_menu = "C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs";
    let rows = vec![
        Row::Header(crate::results::Category::Apps),
        item("Relatório Gerencial", start_menu, false, true),
        Row::Item {
            name: "Relatórios do Mês".into(),
            folder: "Microsoft Store".into(),
            path: "shell:AppsFolder\\Contoso.Reports_8wekyb3d8bbwe!App".into(),
            is_dir: false,
            is_app: true,
        },
        Row::Header(crate::results::Category::Files),
        item(
            "relatorio-vendas-2026.xlsx",
            &format!("{documents}\\Trabalho"),
            false,
            false,
        ),
        item(
            "Relatório Anual 2025.pdf",
            &format!("{documents}\\Trabalho\\Arquivo"),
            false,
            false,
        ),
        item("relatorio_mensal.docx", documents, false, false),
        item(
            "relatorio-consolidado-de-vendas-por-regiao-e-por-vendedor-exercicio-2026-versao-final-revisada.xlsx",
            &format!("{documents}\\Financeiro\\Contabilidade\\Relatorios\\2026"),
            false,
            false,
        ),
        Row::Header(crate::results::Category::Folders),
        item("Relatórios", &format!("{documents}\\Trabalho"), true, false),
    ];
    let items = item_paths(&rows);
    let favorite = match &rows[items[3]] {
        Row::Item { path, .. } => path.clone(),
        _ => String::new(),
    };
    popup.set_query("relat".into());
    popup.set_expanded(true);
    popup.set_rows(result_model(&rows, &[favorite.as_str()], &[]));
    popup.set_apps_count(2);
    popup.set_files_count(340);
    popup.set_folders_count(12);
    let model = popup.get_rows();
    for (index, total) in [(3, 340), (8, 12)] {
        if let Some(mut row) = model.row_data(index) {
            row.total = total;
            model.set_row_data(index, row);
        }
    }
    let ages = [
        (items[2], (3, 2)),
        (items[3], (4, 0)),
        (items[4], (5, 3)),
        (items[5], (7, 202_512)),
        (items[6], (6, 612)),
    ];
    let model = popup.get_rows();
    for (index, (kind, value)) in ages {
        if let Some(mut row) = model.row_data(index) {
            row.age_kind = kind;
            row.age_value = value;
            model.set_row_data(index, row);
        }
    }
    popup.set_selected(items[2] as i32);
    footer_status(&popup);
    Ok(popup)
}

fn search_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    popup_frame(&search_popup(design, dark)?, design)
}

fn actions_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    let popup = actions_popup(design, dark)?;
    slint::platform::update_timers_and_animations();
    popup.set_panel_open(true);
    popup_frame(&popup, design)
}

fn actions_popup(design: &Design, dark: bool) -> Result<Popup, Box<dyn Error>> {
    let popup = search_popup(design, dark)?;
    let row = popup
        .get_rows()
        .row_data(popup.get_selected() as usize)
        .unwrap_or_default();
    let facts = actions::RowFacts {
        is_app: row.is_app,
        is_dir: row.is_dir,
        readable: row.readable,
        favorite: row.favorite,
        ..Default::default()
    };
    let entries = actions::popup_actions(&facts, false);
    let visible: Vec<usize> = (0..entries.len()).collect();
    popup.set_panel_rows(crate::panel_rows(
        &popup,
        &entries,
        &visible,
        false,
        row.favorite,
    ));
    popup.set_panel_title(row.title);
    Ok(popup)
}

fn home_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    popup_frame(&home_popup(design, dark)?, design)
}

fn home_popup(design: &Design, dark: bool) -> Result<Popup, Box<dyn Error>> {
    let popup = Popup::new()?;
    themed!(popup, design, dark);
    let start_menu = "C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs";
    let favorites = [
        Favorite {
            path: format!("{start_menu}\\Mozilla Firefox.lnk"),
            name: "Mozilla Firefox".into(),
            is_dir: false,
            is_app: true,
        },
        Favorite {
            path: "C:\\Users\\ana\\Documents\\Trabalho".into(),
            name: "Trabalho".into(),
            is_dir: true,
            is_app: false,
        },
    ];
    let suggestions = [
        format!("{start_menu}\\Visual Studio Code.lnk"),
        format!("{start_menu}\\Calculadora.lnk"),
        format!("{start_menu}\\Bloco de Notas.lnk"),
    ];
    let favorite_refs: Vec<&Favorite> = favorites.iter().collect();
    let suggestion_refs: Vec<&str> = suggestions.iter().map(String::as_str).collect();
    let rows = home_rows(&favorite_refs, &suggestion_refs, &[]);
    let starred: Vec<&str> = favorites.iter().map(|f| f.path.as_str()).collect();
    popup.set_expanded(true);
    popup.set_home(true);
    popup.set_rows(result_model(
        &rows,
        &starred,
        &crate::results::suggested_flags(&rows),
    ));
    popup.set_selected(item_paths(&rows)[0] as i32);
    footer_status(&popup);
    Ok(popup)
}

fn window_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    popup_frame(&window_popup(design, dark)?, design)
}

fn window_popup(design: &Design, dark: bool) -> Result<Popup, Box<dyn Error>> {
    let popup = Popup::new()?;
    themed!(popup, design, dark);
    popup.set_query("janela".into());
    popup.set_expanded(true);
    popup.set_window_title(crate::window_cmd::cut_title("Visual Studio Code").into());
    let rows = with_commands(Vec::new(), "janela", false, Available::all(true));
    popup.set_rows(result_model(&rows, &[], &[]));
    popup.set_selected(item_paths(&rows)[0] as i32);
    Ok(popup)
}

fn system_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    let popup = Popup::new()?;
    themed!(popup, design, dark);
    popup.set_query("sistema".into());
    popup.set_expanded(true);
    let rows = with_commands(Vec::new(), "sistema", false, Available::all(true));
    popup.set_rows(result_model(&rows, &[], &[]));
    popup.set_selected(item_paths(&rows)[0] as i32);
    popup_frame(&popup, design)
}

fn armed_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    let popup = armed_popup(design, dark)?;
    popup.set_armed_cmd(crate::sys_cmd::Command::ShutDown.index());
    popup_frame(&popup, design)
}

/// The popup with a system command selected and not yet armed.
fn armed_popup(design: &Design, dark: bool) -> Result<Popup, Box<dyn Error>> {
    let popup = Popup::new()?;
    themed!(popup, design, dark);
    popup.set_query("desligar".into());
    popup.set_expanded(true);
    let start_menu = "C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs";
    let rows = vec![
        Row::Header(crate::results::Category::Apps),
        item("Desligar Wi-Fi", start_menu, false, true),
        Row::Header(crate::results::Category::Files),
        item("desligar-servidor.ps1", "D:\\Scripts\\infra", false, false),
        item("como-desligar.md", "D:\\Notas\\2026", false, false),
        item("desligamento-jan.xlsx", "C:\\RH\\2026", false, false),
    ];
    let rows = with_commands(rows, "desligar", false, Available::all(true));
    popup.set_rows(result_model(&rows, &[], &[]));
    popup.set_selected(item_paths(&rows)[0] as i32);
    Ok(popup)
}

fn capture_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    let popup = Popup::new()?;
    themed!(popup, design, dark);
    popup.set_query("print".into());
    popup.set_window_title("Visual Studio Code".into());
    popup.set_expanded(true);
    let rows = vec![
        Row::Header(crate::results::Category::Files),
        item("print-da-nota.png", "D:\\Fiscal\\2026", false, false),
        item(
            "printer-driver.exe",
            "C:\\Users\\ana\\Downloads",
            false,
            false,
        ),
    ];
    let rows = with_commands(rows, "print", false, Available::all(true));
    popup.set_rows(result_model(&rows, &[], &[]));
    popup.set_selected(item_paths(&rows)[0] as i32);
    footer_status(&popup);
    popup_frame(&popup, design)
}

fn partial_screen(design: &Design, dark: bool, more: usize) -> Result<Frame, Box<dyn Error>> {
    popup_frame(&partial_popup(design, dark, more)?, design)
}

/// Commands found by the start of a word, above the files but not selected, with `more` other
/// command rows before them.
fn partial_popup(design: &Design, dark: bool, more: usize) -> Result<Popup, Box<dyn Error>> {
    let popup = Popup::new()?;
    themed!(popup, design, dark);

    popup.set_expanded(true);
    let mut rows = vec![Row::Header(crate::results::Category::Files)];
    rows.extend((1..=12).map(|n| item(&format!("tela-{n:02}.png"), "D:\\Fotos", false, false)));
    let rows = with_commands(rows, "tela", false, Available::all(true));
    popup.set_query("tela".into());
    popup.set_window_title("Visual Studio Code".into());
    let filler = with_commands(Vec::new(), "esquerda", false, Available::all(true));
    let rows: Vec<Row> = filler.into_iter().take(more).chain(rows).collect();
    popup.set_rows(result_model(&rows, &[], &[]));
    let selected = initial_selection(&rows).map_or(-1, |index| index as i32);
    popup.set_selected(selected);
    footer_status(&popup);
    Ok(popup)
}

fn browse_screen(design: &Design, dark: bool, term: &str) -> Result<Frame, Box<dyn Error>> {
    let popup = Popup::new()?;
    themed!(popup, design, dark);
    let query = format!(">{term}");
    popup.set_query(query.as_str().into());
    popup.set_empty_query(query.into());
    popup.set_browsing(true);
    popup.set_expanded(true);
    popup.set_window_title("Visual Studio Code".into());
    let rows = browse_rows(term, false, Available::all(true));
    popup.set_rows(result_model(&rows, &[], &[]));
    popup.set_selected(initial_selection(&rows).map_or(-1, |index| index as i32));
    footer_status(&popup);
    popup_frame(&popup, design)
}

fn mask_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    popup_frame(&mask_popup(design, dark)?, design)
}

fn mask_popup(design: &Design, dark: bool) -> Result<Popup, Box<dyn Error>> {
    let popup = Popup::new()?;
    themed!(popup, design, dark);
    let settings = Settings::default();
    let masks = settings.compiled_masks();
    let entries = settings.mask_entries();
    let query = "limpar 123.456.789-09";
    let (word, rest) = mask_cmd::split_chip(query).ok_or("the mask command has no chip")?;
    popup.set_command_chip(word.into());
    popup.set_chip_kind(0);
    popup.set_query(rest.into());
    popup.set_expanded(true);
    let command = mask_cmd::parse(query).ok_or("the mask command did not parse")?;
    let view = mask_cmd::view(&command, &masks, &[], 0);
    let rows = mask_cmd::rows(&view, &[]);
    let lines: Vec<MaskRow> = rows
        .iter()
        .map(|row| crate::mask_line(row, &masks, &entries, &[]))
        .collect();
    let copy = view.outcome.is_some();
    let card = view.outcome.map(|outcome| MaskCard {
        input: mask_cmd::preview(&view.input, 60).into(),
        output: mask_cmd::preview(&outcome.output, 60).into(),
        mask: outcome.mask.into(),
        count: outcome.count as i32,
        generated: false,
    });
    crate::draw_panel(&popup, card, Some(lines), &[], &rows, copy);
    footer_status(&popup);
    Ok(popup)
}

/// Draws the same numbers every time, so the generator screens do not change between runs.
struct Fixed(u32);

impl tex_mask::Random for Fixed {
    fn below(&mut self, n: u32) -> Option<u32> {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        Some((self.0 >> 8) % n)
    }
}

fn empty_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    let popup = Popup::new()?;
    themed!(popup, design, dark);
    popup.set_query("orcamento 2031".into());
    popup.set_empty_query("orcamento 2031".into());
    popup.set_expanded(true);
    popup.set_apps_count(0);
    popup.set_files_count(0);
    popup.set_folders_count(0);
    popup_frame(&popup, design)
}

fn generator_popup(design: &Design, dark: bool, rest: &str) -> Result<Popup, Box<dyn Error>> {
    let popup = Popup::new()?;
    themed!(popup, design, dark);
    let settings = Settings::default();
    let generators = settings.compiled_generators(false);
    let entries = settings.generator_entries(false);
    let options = settings.generate.options();
    let query = format!("gerar {rest}");
    let command = mask_cmd::parse(&query).ok_or("the generator command did not parse")?;
    popup.set_command_chip("gerar".into());
    popup.set_chip_kind(2);
    popup.set_query(rest.into());
    popup.set_expanded(true);
    let view = gen_cmd::view(&command, &generators);
    let mut cache = None;
    let values = view.request.and_then(|request| {
        gen_cmd::values(&mut cache, request, &generators, options, &mut Fixed(7))
    });
    let card = match (view.request, values.as_deref()) {
        (Some(request), Some([first, ..])) => Some(MaskCard {
            input: gen_cmd::input(request, &generators).into(),
            output: mask_cmd::preview(first, 60).into(),
            mask: generators
                .get(request.generator)
                .map_or_else(String::new, |generator| generator.name.clone())
                .into(),
            count: request.amount as i32,
            generated: true,
        }),
        _ => None,
    };
    let rows = gen_cmd::rows(&view, card.is_some());
    let lines: Vec<MaskRow> = rows
        .iter()
        .map(|row| crate::gen_line(row, &generators, &entries, options))
        .collect();
    let copy = card.is_some();
    crate::draw_panel(&popup, card, Some(lines), &[], &rows, copy);
    footer_status(&popup);
    Ok(popup)
}

fn chip_empty_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    popup_frame(&generator_popup(design, dark, "")?, design)
}

fn chip_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    popup_frame(&generator_popup(design, dark, "cpf 3")?, design)
}

fn history_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    history_frame(&history_window(design, dark)?, design)
}

fn history_actions_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    let window = history_window(design, dark)?;
    let row = window
        .get_rows()
        .row_data(window.get_selected() as usize)
        .unwrap_or_default();
    let paste_default = window.get_paste_by_default();
    let entries = actions::history_actions(row.kind == 0, paste_default);
    let visible: Vec<usize> = (0..entries.len()).collect();
    window.set_panel_rows(crate::panel_rows(
        &window,
        &entries,
        &visible,
        !paste_default,
        row.favorite,
    ));
    slint::platform::update_timers_and_animations();
    window.set_panel_open(true);
    history_frame(&window, design)
}

fn history_images_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    let window = history_images_window(design, dark)?;
    slint::platform::update_timers_and_animations();
    history_frame(&window, design)
}

fn history_images_window(design: &Design, dark: bool) -> Result<HistoryWindow, Box<dyn Error>> {
    let window = history_window(design, dark)?;
    let now = LocalTime {
        year: 2026,
        month: 12,
        day: 18,
        hour: 16,
        minute: 40,
    };
    let shots = [
        ("captura-tela-01.png", 96, 54, 0, false, 14, 10),
        ("logo-cliente.png", 60, 60, 1, true, 13, 20),
        ("recibo.png", 44, 96, 2, false, 12, 5),
        ("grafico.png", 96, 40, 3, false, 11, 30),
        ("mockup-home.png", 96, 64, 4, true, 10, 12),
        ("captura-tela-02.png", 96, 54, 5, false, 9, 48),
        ("foto-obra.png", 72, 96, 6, false, 8, 15),
        ("icone.png", 48, 48, 7, false, 7, 2),
    ];
    let rows: Vec<HistoryRow> = shots
        .iter()
        .map(|&(name, width, height, seed, favorite, hour, minute)| {
            let when = LocalTime {
                hour,
                minute,
                ..now
            };
            let mut row = history_row(1, name, 48_213, when, now, favorite);
            row.thumbnail = thumbnail_of(width, height, seed);
            row.width = 1920;
            row.height = 1080;
            row
        })
        .collect();
    window.set_filter(3);
    window.set_rows(ModelRc::new(VecModel::from(rows)));
    window.set_selected(4);
    window.set_selected_headers(1);
    window.set_content_kind(1);
    window.set_detail_kind(1);
    window.set_detail_image(thumbnail_of(96, 64, 4));
    window.set_detail_source("snagit".into());
    Ok(window)
}

fn history_window(design: &Design, dark: bool) -> Result<HistoryWindow, Box<dyn Error>> {
    let window = HistoryWindow::new()?;
    themed!(window, design, dark);
    let now = LocalTime {
        year: 2026,
        month: 12,
        day: 18,
        hour: 16,
        minute: 40,
    };
    let at = |day: u8, hour: u8, minute: u8| LocalTime {
        day,
        hour,
        minute,
        ..now
    };
    let text = |title: &str, size: u64, when: LocalTime, favorite: bool| {
        history_row(0, title, size, when, now, favorite)
    };
    let image = |name: &str, size: u64, when: LocalTime, favorite: bool| {
        let mut row = history_row(1, name, size, when, now, favorite);
        row.thumbnail = sample_thumbnail();
        row.width = 1920;
        row.height = 1080;
        row
    };
    let quote = "Olá, Marina!\n\nSegue o orçamento revisado com os ajustes que combinamos na reunião de ontem:\n\n- estrutura metálica: R$ 18.400,00\n- mão de obra (12 dias): R$ 9.600,00\n- frete e montagem: R$ 1.250,00\n\nTotal: R$ 29.250,00. Validade de 15 dias.";
    let rows = vec![
        text(
            "Olá, Marina! Segue o orçamento revisado com os ajustes que combinamos na reunião de ontem",
            quote.len() as u64,
            at(18, 14, 32),
            false,
        ),
        image("captura-tela-01.png", 48_213, at(18, 14, 10), false),
        text(
            "https://github.com/LuizFer1/Tex/releases/latest",
            47,
            at(18, 13, 58),
            true,
        ),
        text("482.193.570-09", 14, at(18, 11, 20), false),
        text(
            "SELECT * FROM pedidos WHERE status = 'aberto' ORDER BY criado_em DESC",
            69,
            at(18, 10, 2),
            false,
        ),
        image("logo-cliente.png", 15_480, at(17, 18, 45), true),
        text("Reunião às 15h na sala 3", 26, at(17, 16, 11), false),
    ];
    let dates: Vec<[i32; 3]> = rows
        .iter()
        .map(|r| [r.date_day, r.date_month, r.date_year])
        .collect();
    let selected = 0;
    window.set_current_year(i32::from(now.year));
    window.set_rows(ModelRc::new(VecModel::from(rows)));
    window.set_selected(selected);
    window.set_selected_headers(day_starts_through(&dates, selected as usize) as i32);
    window.set_content_text(quote.into());
    window.set_content_kind(0);
    window.set_detail_text(quote.into());
    window.set_detail_chars(quote.chars().count() as i32);
    window.set_detail_words(quote.split_whitespace().count() as i32);
    window.set_detail_source("outlook".into());
    window.set_detail_kind(0);
    Ok(window)
}

fn history_frame(window: &HistoryWindow, design: &Design) -> Result<Frame, Box<dyn Error>> {
    let (tab_radius, body_radius) = design.cut_radii();
    let cut = CutSize::Tabbed(
        window.get_tab_width(),
        window.get_tab_height(),
        tab_radius,
        body_radius,
    );
    render(window, || (HISTORY_WIDTH, HISTORY_HEIGHT), Some(cut))
}

fn history_row(
    kind: i32,
    title: &str,
    size: u64,
    when: LocalTime,
    now: LocalTime,
    favorite: bool,
) -> HistoryRow {
    let parts = when_parts(when, now, false);
    let size = size_parts(size, ',');
    HistoryRow {
        id: SharedString::from(format!(
            "{}",
            when.day as u32 * 10_000 + when.hour as u32 * 100 + when.minute as u32
        )),
        kind,
        title: title.into(),
        favorite,
        day: parts.day,
        time: parts.time.into(),
        date_day: parts.date[0],
        date_month: parts.date[1],
        date_year: parts.date[2],
        size_value: size.value.into(),
        size_unit: size.unit,
        ..Default::default()
    }
}

fn sample_thumbnail() -> Image {
    thumbnail_of(96, 54, 0)
}

fn thumbnail_of(width: u32, height: u32, seed: u8) -> Image {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let sun = (x as i32 - (width * 7 / 10) as i32).pow(2)
                + (y as i32 - (height * 3 / 10) as i32).pow(2)
                < (height * height / 36) as i32;
            let hill = y as i32 > (height * 7 / 10) as i32 - ((x as f32 / 9.0).sin() * 6.0) as i32;
            let pixel = if sun {
                [250, 214, 96, 255]
            } else if hill {
                [64, 140, 84, 255]
            } else {
                [
                    90 + (y * 2) as u8,
                    150u8.wrapping_add(y as u8).wrapping_add(seed * 20),
                    220u8.wrapping_sub(seed * 25),
                    255,
                ]
            };
            pixels.extend(pixel);
        }
    }
    crate::rgba_image(&Rgba {
        width,
        height,
        pixels,
    })
}

fn hud_screen(design: &Design, dark: bool, message: hud::Message) -> Result<Frame, Box<dyn Error>> {
    let hud = HudWindow::new()?;
    hud.set_kind(message as i32);
    app::apply_language(Language::PtBr);
    crate::apply_design(
        &hud.global::<Tokens>(),
        &hud.global::<Artwork>(),
        design,
        dark,
        NO_MOTION,
    );
    render(&hud, || (hud.get_pill_width(), 36.0), None)
}

fn bar_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    let bar = SnipBar::new()?;
    bar.set_mode(0);
    crate::apply_design(
        &bar.global::<Tokens>(),
        &bar.global::<Artwork>(),
        design,
        dark,
        NO_MOTION,
    );
    render(
        &bar,
        || (bar.get_bar_width(), bar.get_bar_height()),
        Some(CutSize::Round(bar.get_corner())),
    )
}

fn countdown_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    let countdown = SnipCountdown::new()?;
    countdown.set_seconds(3);
    crate::apply_design(
        &countdown.global::<Tokens>(),
        &countdown.global::<Artwork>(),
        design,
        dark,
        NO_MOTION,
    );
    render(
        &countdown,
        || (countdown.get_pill_width(), 36.0),
        Some(CutSize::Round(18.0)),
    )
}

fn preview_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    preview_with(design, dark, false)
}

fn preview_not_saved_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    preview_with(design, dark, true)
}

fn preview_with(design: &Design, dark: bool, not_saved: bool) -> Result<Frame, Box<dyn Error>> {
    let preview = SnipPreview::new()?;
    preview.set_picture(rgba_image(&fabricated_picture()));
    preview.set_not_saved(not_saved);
    crate::apply_design(
        &preview.global::<Tokens>(),
        &preview.global::<Artwork>(),
        design,
        dark,
        NO_MOTION,
    );
    render(
        &preview,
        || (preview.get_card_width(), preview.get_card_height()),
        Some(CutSize::Round(preview.get_corner())),
    )
}

/// A made-up screen for the preview: a desktop, a window with a title bar and a few lines of text.
fn fabricated_picture() -> Rgba {
    let (width, height) = (560u32, 315u32);
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let inside = (60..470).contains(&x) && (48..270).contains(&y);
            let title = inside && y < 84;
            let line = inside && y >= 104 && (y - 104) % 26 < 8 && (92..430).contains(&x);
            let rgb = if title {
                [0x2e, 0x9e, 0x3f]
            } else if line {
                [0x7a, 0x6a, 0x48]
            } else if inside {
                [0xff, 0xfa, 0xec]
            } else {
                let shade = (x * 255 / width) as u8;
                [
                    0x5d_u8.saturating_add(shade / 4),
                    0x8f,
                    0xc9_u8.saturating_sub(shade / 3),
                ]
            };
            pixels.extend([rgb[0], rgb[1], rgb[2], 255]);
        }
    }
    Rgba {
        width,
        height,
        pixels,
    }
}

/// A made-up screen for the editor: a desktop with a window of text, and a transparent corner
/// the way a freeform capture leaves it.
fn editor_picture() -> Picture {
    let (width, height) = (1120u32, 700u32);
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let window = (120..1000).contains(&x) && (70..630).contains(&y);
            let title = window && y < 112;
            let line = window && y >= 150 && (y - 150) % 34 < 12 && (150..900).contains(&x);
            let transparent = x < 90 && y > 520;
            let rgb = if title {
                [0x2e, 0x9e, 0x3f]
            } else if line {
                [0x7a, 0x6a, 0x48]
            } else if window {
                [0xff, 0xfa, 0xec]
            } else {
                let shade = (x * 255 / width) as u8;
                [
                    0x5d_u8.saturating_add(shade / 4),
                    0x8f,
                    0xc9_u8.saturating_sub(shade / 3),
                ]
            };
            let alpha = if transparent { 0 } else { 255 };
            pixels.extend([rgb[0], rgb[1], rgb[2], alpha]);
        }
    }
    Picture {
        width,
        height,
        pixels,
    }
}

/// The editor with a picture, some ink drawn with the real sketch, and `setup` applied, shown at
/// `size` logical pixels.
fn editor_with(
    design: &Design,
    dark: bool,
    size: (f32, f32),
    setup: impl FnOnce(&mut editor_client::Editor),
) -> Result<Frame, Box<dyn Error>> {
    let window = SnipEditor::new()?;
    crate::apply_design(
        &window.global::<Tokens>(),
        &window.global::<Artwork>(),
        design,
        dark,
        NO_MOTION,
    );
    window
        .window()
        .set_size(slint::LogicalSize::new(size.0, size.1));
    window.show()?;
    slint::platform::update_timers_and_animations();
    let mut editor = editor_client::Editor::new(window.clone_strong(), editor_picture(), 1.0);
    editor.ink_stroke(
        Tool::Highlighter,
        &[(170.0, 162.0), (420.0, 168.0), (880.0, 160.0)],
    );
    editor.ink_stroke(
        Tool::Pen,
        &[
            (220.0, 260.0),
            (300.0, 330.0),
            (380.0, 250.0),
            (470.0, 340.0),
            (560.0, 262.0),
        ],
    );
    editor.ink_stroke(Tool::Pen, &[(640.0, 420.0), (760.0, 520.0)]);
    setup(&mut editor);
    editor_client::apply(&window, &editor.controls(), None);
    render(&window, || size, None)?;
    editor.resize((window.get_area_width(), window.get_area_height()), 1.0);
    let image = editor.paint();
    editor_client::apply(&window, &editor.controls(), image);
    render(&window, || size, None)
}

fn editor_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    editor_with(design, dark, (1000.0, 700.0), |_| {})
}

fn editor_crop_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    editor_with(design, dark, (1000.0, 700.0), |editor| {
        editor.show_crop(Rect {
            x: 180,
            y: 120,
            w: 760,
            h: 440,
        });
    })
}

fn editor_asking_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    editor_with(design, dark, (1000.0, 700.0), |editor| editor.ask_close())
}

fn editor_min_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    editor_with(design, dark, (720.0, 480.0), |_| {})
}

fn editor_crop_min_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    editor_with(design, dark, (720.0, 480.0), |editor| {
        editor.show_crop(Rect {
            x: 120,
            y: 90,
            w: 560,
            h: 300,
        });
    })
}

fn settings_screen(design: &Design, dark: bool, tab: i32) -> Result<Frame, Box<dyn Error>> {
    settings_sized(design, dark, tab, (SETTINGS_WIDTH, SETTINGS_HEIGHT))
}

fn settings_sized(
    design: &Design,
    dark: bool,
    tab: i32,
    size: (f32, f32),
) -> Result<Frame, Box<dyn Error>> {
    let window = settings_window(design, dark)?;
    window.set_current_tab(tab);
    render(&window, || size, None)
}

fn catalog_open_screen(
    design: &Design,
    dark: bool,
    size: (f32, f32),
) -> Result<Frame, Box<dyn Error>> {
    let window = settings_window(design, dark)?;
    window.set_catalog_open(CatalogOpen {
        text: true,
        capture: true,
        system: true,
        window: true,
    });
    window.set_current_tab(3);
    render(&window, || size, None)
}

fn catalog_filter_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    let window = settings_window(design, dark)?;
    let mut settings = Settings::default();
    settings.search.system_commands = false;
    window.set_system_commands(false);
    window.set_current_tab(3);
    slint::platform::update_timers_and_animations();
    window.set_catalog_filter("desl".into());
    crate::fill_catalog(&window, &settings, true);
    render(&window, || (SETTINGS_WIDTH, SETTINGS_HEIGHT), None)
}

fn settings_window(design: &Design, dark: bool) -> Result<SettingsWindow, Box<dyn Error>> {
    let window = SettingsWindow::new()?;
    themed!(window, design, dark);
    let mut settings = Settings::default();
    settings.search.excluded_folders = vec!["D:\\Backups".into(), "C:\\Jogos\\Biblioteca".into()];
    crate::fill_values(&window, &settings);
    let shortcut = Shortcut::parse(DEFAULT_HOTKEY).ok_or("default hotkey")?;
    let history = Shortcut::parse(DEFAULT_HISTORY_HOTKEY).ok_or("default history hotkey")?;
    window.set_version(env!("CARGO_PKG_VERSION").into());
    window.set_current_tab(0);
    window.set_language(1);
    window.set_theme(if dark { 2 } else { 1 });
    window.set_design(i32::from(design.glass));
    crate::fill_design_previews(&window, dark);
    window.set_hotkey_text(shortcut.display().into());
    window.set_hotkey_keys(crate::keys_model(&shortcut));
    window.set_history_hotkey_text(history.display().into());
    window.set_history_hotkey_keys(crate::keys_model(&history));
    window.set_start_with_windows(true);
    window.set_auto_update(true);
    window.set_update_state(2);
    window.set_drives(ModelRc::new(VecModel::from(vec![
        DriveRow {
            letter: "C".into(),
            state: 1,
            percent: 100,
            entries: "1.204.311".into(),
            ..Default::default()
        },
        DriveRow {
            letter: "D".into(),
            percent: 42,
            ..Default::default()
        },
    ])));
    crate::fill_catalog(&window, &settings, true);
    Ok(window)
}

fn kit_screen(design: &Design, dark: bool) -> Result<Frame, Box<dyn Error>> {
    let preview = KitPreview::new()?;
    themed!(preview, design, dark);
    render(&preview, || (700.0, 594.0), None)
}

#[cfg(test)]
mod motion_tests;

#[cfg(test)]
mod tests {
    use super::*;

    const W: i32 = 700;
    const H: i32 = 420;
    const TAB_W: i32 = 120;
    const TAB_H: i32 = 30;
    const RADIUS: i32 = 12;

    fn inside(x: i32, y: i32) -> bool {
        inside_with(x, y, RADIUS, RADIUS)
    }

    fn inside_with(x: i32, y: i32, tab_radius: i32, body_radius: i32) -> bool {
        let cut = Cut::Tabbed {
            tab_width: TAB_W,
            tab_height: TAB_H,
            tab_radius,
            body_radius,
        };
        inside_region(x, y, W, H, &cut)
    }

    #[test]
    fn a_plain_window_is_cut_to_its_rounded_corners() {
        let cut = Cut::Round { radius: 8 };
        assert!(!inside_region(0, 0, W, H, &cut));
        assert!(!inside_region(1, 1, W, H, &cut));
        assert!(inside_region(3, 3, W, H, &cut));
        assert!(inside_region(W / 2, 0, W, H, &cut));
        assert!(inside_region(0, H / 2, W, H, &cut));
        assert!(!inside_region(W - 1, H - 1, W, H, &cut));
    }

    #[test]
    fn the_tab_and_the_body_are_inside() {
        assert!(inside(TAB_W / 2, 5));
        assert!(inside(W / 2, H / 2));
        assert!(inside(5, TAB_H + 20));
    }

    #[test]
    fn the_area_beside_the_tab_is_outside() {
        assert!(!inside(TAB_W + 30, 5));
        assert!(!inside(W - 1, 0));
        assert!(!inside(W / 2, TAB_H - 1));
    }

    #[test]
    fn the_tab_top_left_corner_is_rounded() {
        assert!(!inside(0, 0));
        assert!(inside(RADIUS, 0));
        assert!(inside(0, RADIUS));
    }

    #[test]
    fn the_body_keeps_a_square_top_left_corner() {
        assert!(inside(0, TAB_H));
        assert!(inside(1, TAB_H + 1));
    }

    #[test]
    fn the_other_body_corners_are_rounded() {
        assert!(!inside(W - 1, TAB_H));
        assert!(!inside(W - 1, H - 1));
        assert!(!inside(0, H - 1));
        assert!(inside(W - RADIUS - 1, H - 1));
        assert!(inside(W - 1, TAB_H + RADIUS + 1));
    }

    #[test]
    fn the_tab_and_the_body_use_their_own_radius() {
        let (tab, body) = (6, 18);
        assert!(inside_with(tab, 0, tab, body));
        assert!(!inside_with(0, 0, tab, body));
        assert!(inside_with(W - body - 1, H - 1, tab, body));
        assert!(!inside_with(W - tab - 1, H - 1, tab, body));
        assert!(!inside_with(W - 1, TAB_H, tab, body));
        assert!(inside_with(W - 1, TAB_H + body + 1, tab, body));
        assert!(inside_with(0, TAB_H, tab, body));
        assert!(inside_with(body, TAB_H, tab, body));
    }

    #[test]
    fn a_wider_tab_radius_cuts_more_of_the_tab_corner() {
        assert!(inside_with(8, 0, 6, 18));
        assert!(!inside_with(8, 0, 18, 18));
    }

    #[test]
    fn pixels_past_the_window_are_outside() {
        assert!(!inside(-1, 5));
        assert!(!inside(W + 1, H / 2));
        assert!(!inside(W / 2, H + 1));
    }
}
