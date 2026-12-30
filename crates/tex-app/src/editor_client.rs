//! The picture editor: one window at a time, opened from a capture's preview. It owns the sketch
//! and the canvas, takes the pointer and the keys, and copies or saves the picture. The state
//! lives on the UI thread; the clipboard and the file are written on threads that come back
//! through the event loop. A picture change is painted once per turn of the loop.

use std::cell::RefCell;
use std::io;
use std::path::PathBuf;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use slint::winit_030::winit::event::WindowEvent as WinitEvent;
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{
    CloseRequestResponse, ComponentHandle, Image, LogicalSize, ModelRc, PhysicalPosition,
    Rgba8Pixel, SharedPixelBuffer, SharedString, Timer, VecModel,
};
use tex_clipboard::{Rgba, encode_png};
use tex_platform::{
    local_time, lock_foreground, pick_save, replace_file, round_corners, take_foreground,
    work_area_under_cursor,
};
use tex_snip::{Canvas, Picture, Point, Rect, Sketch, Stroke, View};

use crate::editor::{
    self, Answer, Ask, Choice, Grab, Handle, Next, Opening, Shortcut, Style, Tool,
};
use crate::frame;
use crate::placement::centered_origin;
use crate::snip_client::{self, to_rgba};
use crate::{Artwork, SnipEditor, Tokens, passive, window_hwnd};

/// Sub-pixel moves of the pen are not stored: a point is kept when it is this far from the last.
const STEP: f32 = 0.5;
/// How much one wheel delta changes the zoom, as an exponent, capped per event.
const ZOOM_PER_DELTA: f32 = 0.005;
const ZOOM_CAP: f32 = 0.5;

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
    static FORWARD: Timer = Timer::default();
}

/// What a change means for the window: the picture to paint again, or only its controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Dirty {
    picture: bool,
    controls: bool,
}

impl Dirty {
    const NONE: Dirty = Dirty {
        picture: false,
        controls: false,
    };
    const CONTROLS: Dirty = Dirty {
        picture: false,
        controls: true,
    };
    const PICTURE: Dirty = Dirty {
        picture: true,
        controls: true,
    };
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    Handle(Handle),
    Move { from: (f32, f32), start: Rect },
    New { anchor: (f32, f32) },
}

/// The crop being chosen: a frame over the visible picture, and the drag that moves it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Crop {
    frame: Rect,
    drag: Option<Drag>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Notice {
    None,
    Clipboard,
    Save(String),
}

/// The state of the open editor. Nothing here calls Slint: the window is updated from values that
/// `controls` and `paint` return, after the borrow ends.
pub(crate) struct Editor {
    window: SnipEditor,
    sketch: Sketch,
    canvas: Canvas,
    view: View,
    fitted: bool,
    dpi: f32,
    tool: Tool,
    /// The last pen or highlighter: its palette is the one the toolbar shows.
    ink: Tool,
    pen: Style,
    highlighter: Style,
    stroke: Option<Stroke>,
    erasing: bool,
    crop: Option<Crop>,
    revision: u64,
    copies: u64,
    last_copy: u64,
    painting: bool,
    ask: Option<Ask>,
    pending: Option<Picture>,
    notice: Notice,
    saving: bool,
}

/// The window's controls, computed from the editor and set on the window afterwards.
pub(crate) struct Controls {
    tool: i32,
    swatches: Vec<slint::Color>,
    swatch: i32,
    width_step: i32,
    can_undo: bool,
    can_redo: bool,
    dirty: bool,
    cropping: bool,
    asking: bool,
    status: String,
    crop: Option<[f32; 4]>,
    picture: [f32; 4],
    view: (i32, i32),
    notice: (i32, String),
}

impl Editor {
    pub(crate) fn new(window: SnipEditor, picture: Picture, dpi: f32) -> Editor {
        Editor {
            window,
            sketch: Sketch::new(picture),
            canvas: Canvas::new(),
            view: View {
                scale: 1.0,
                x: 0.0,
                y: 0.0,
                width: 0,
                height: 0,
            },
            fitted: true,
            dpi,
            tool: Tool::Pen,
            ink: Tool::Pen,
            pen: Style::PEN,
            highlighter: Style::HIGHLIGHTER,
            stroke: None,
            erasing: false,
            crop: None,
            revision: 0,
            copies: 0,
            last_copy: 0,
            painting: false,
            ask: None,
            pending: None,
            notice: Notice::None,
            saving: false,
        }
    }

    /// Takes the canvas size (logical pixels) and the scale of the window. True when the view
    /// changed.
    pub(crate) fn resize(&mut self, size: (f32, f32), dpi: f32) -> Dirty {
        self.dpi = dpi;
        let width = (size.0 * dpi).round().max(0.0) as u32;
        let height = (size.1 * dpi).round().max(0.0) as u32;
        if (width, height) == (self.view.width, self.view.height) {
            return Dirty::NONE;
        }
        let bounds = self.sketch.crop_rect();
        self.view = editor::resized(self.view, &bounds, self.fitted, width, height);
        Dirty::PICTURE
    }

    /// The picture as the view shows it, when there is a canvas to show it on.
    pub(crate) fn paint(&mut self) -> Option<Image> {
        if self.view.width == 0 || self.view.height == 0 {
            return None;
        }
        let picture = self
            .canvas
            .draw(&self.sketch, &self.view, self.stroke.as_ref());
        Some(Image::from_rgba8(
            SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                &picture.pixels,
                picture.width,
                picture.height,
            ),
        ))
    }

    pub(crate) fn controls(&self) -> Controls {
        let bounds = self.sketch.crop_rect();
        let to_logical = |area: editor::Area| {
            [
                area.x / self.dpi,
                area.y / self.dpi,
                area.w / self.dpi,
                area.h / self.dpi,
            ]
        };
        let style = self.style(self.ink);
        Controls {
            tool: self.tool.index(),
            swatches: editor::colors(self.ink)
                .iter()
                .map(|hex| {
                    let [r, g, b] = editor::rgb(*hex);
                    slint::Color::from_rgb_u8(r, g, b)
                })
                .collect(),
            swatch: style.color as i32,
            width_step: style.width as i32,
            can_undo: self.sketch.can_undo(),
            can_redo: self.sketch.can_redo(),
            dirty: self.sketch.is_dirty(),
            cropping: self.crop.is_some(),
            asking: self.ask.is_some(),
            status: format!("{}%", (self.view.scale * 100.0).round()),
            crop: self
                .crop
                .map(|crop| to_logical(editor::area_of(&self.view, &bounds, &crop.frame))),
            picture: to_logical(editor::area_of(&self.view, &bounds, &bounds)),
            view: (self.view.width as i32, self.view.height as i32),
            notice: match &self.notice {
                Notice::None => (0, String::new()),
                Notice::Clipboard => (1, String::new()),
                Notice::Save(reason) => (2, reason.clone()),
            },
        }
    }

    fn style(&self, tool: Tool) -> Style {
        match tool {
            Tool::Highlighter => self.highlighter,
            _ => self.pen,
        }
    }

    fn style_mut(&mut self, tool: Tool) -> &mut Style {
        match tool {
            Tool::Highlighter => &mut self.highlighter,
            _ => &mut self.pen,
        }
    }

    fn picture_point(&self, x: f32, y: f32) -> (f32, f32) {
        editor::to_image(
            &self.view,
            &self.sketch.crop_rect(),
            (x * self.dpi, y * self.dpi),
        )
    }

    fn leave_crop(&mut self) -> bool {
        if self.crop.take().is_some() {
            self.tool = self.ink;
            true
        } else {
            false
        }
    }

    pub(crate) fn set_tool(&mut self, tool: Tool) -> Dirty {
        if self.ask.is_some() {
            return Dirty::NONE;
        }
        match tool {
            Tool::Crop => {
                if self.crop.is_none() {
                    self.crop = Some(Crop {
                        frame: self.sketch.crop_rect(),
                        drag: None,
                    });
                }
            }
            Tool::Pen | Tool::Highlighter => {
                self.crop = None;
                self.ink = tool;
            }
            Tool::Eraser => self.crop = None,
        }
        self.tool = tool;
        Dirty::CONTROLS
    }

    /// Picks a colour of the ink's palette; the ink becomes the tool.
    fn choose_color(&mut self, index: usize) -> Dirty {
        if self.ask.is_some() {
            return Dirty::NONE;
        }
        let ink = self.ink;
        if index < editor::colors(ink).len() {
            self.style_mut(ink).color = index;
        }
        self.crop = None;
        self.tool = ink;
        Dirty::CONTROLS
    }

    fn choose_width(&mut self, index: usize) -> Dirty {
        if self.ask.is_some() {
            return Dirty::NONE;
        }
        let ink = self.ink;
        if index < editor::widths(ink).len() {
            self.style_mut(ink).width = index;
        }
        self.crop = None;
        self.tool = ink;
        Dirty::CONTROLS
    }

    fn cancel_crop(&mut self) -> Dirty {
        if self.leave_crop() {
            Dirty::CONTROLS
        } else {
            Dirty::NONE
        }
    }

    pub(crate) fn press(&mut self, x: f32, y: f32) -> Dirty {
        if self.ask.is_some() {
            return Dirty::NONE;
        }
        let at = self.picture_point(x, y);
        if self.crop.is_some() {
            return self.press_crop(x, y, at);
        }
        match self.tool {
            Tool::Eraser => {
                self.erasing = true;
                self.erase(x, y)
            }
            Tool::Pen | Tool::Highlighter => {
                let style = self.style(self.tool);
                let pen = self.tool.pen().unwrap_or(tex_snip::Pen::Pen);
                let color = editor::rgb(editor::colors(self.tool)[style.color]);
                let width = editor::widths(self.tool)[style.width];
                self.stroke = Some(Stroke {
                    pen,
                    color,
                    width,
                    points: vec![Point { x: at.0, y: at.1 }],
                });
                Dirty::PICTURE
            }
            Tool::Crop => Dirty::NONE,
        }
    }

    fn press_crop(&mut self, x: f32, y: f32, at: (f32, f32)) -> Dirty {
        let bounds = self.sketch.crop_rect();
        let Some(crop) = self.crop.as_mut() else {
            return Dirty::NONE;
        };
        let area = editor::area_of(&self.view, &bounds, &crop.frame);
        crop.drag = Some(match editor::grab(area, (x * self.dpi, y * self.dpi)) {
            Grab::Handle(handle) => Drag::Handle(handle),
            Grab::Inside => Drag::Move {
                from: at,
                start: crop.frame,
            },
            Grab::Outside => Drag::New { anchor: at },
        });
        Dirty::CONTROLS
    }

    pub(crate) fn move_to(&mut self, x: f32, y: f32) -> Dirty {
        let at = self.picture_point(x, y);
        let bounds = self.sketch.crop_rect();
        if let Some(crop) = self.crop.as_mut() {
            let Some(drag) = crop.drag else {
                return Dirty::NONE;
            };
            crop.frame = match drag {
                Drag::Handle(handle) => editor::resize(crop.frame, handle, at, &bounds),
                Drag::Move { from, start } => editor::shift(start, from, at, &bounds),
                Drag::New { anchor } => editor::draw(anchor, at, &bounds),
            };
            return Dirty::CONTROLS;
        }
        if self.erasing {
            return self.erase(x, y);
        }
        if let Some(stroke) = self.stroke.as_mut() {
            let last = stroke.points.last().copied();
            let far = last.is_none_or(|last| (last.x - at.0).hypot(last.y - at.1) >= STEP);
            if far {
                stroke.points.push(Point { x: at.0, y: at.1 });
                return Dirty::PICTURE;
            }
        }
        Dirty::NONE
    }

    fn erase(&mut self, x: f32, y: f32) -> Dirty {
        let at = self.picture_point(x, y);
        let radius = editor::ERASER_RADIUS / self.view.scale;
        if self.sketch.erase(Point { x: at.0, y: at.1 }, radius) {
            self.revision += 1;
            Dirty::PICTURE
        } else {
            Dirty::NONE
        }
    }

    pub(crate) fn release(&mut self) -> Dirty {
        if let Some(crop) = self.crop.as_mut() {
            crop.drag = None;
            return Dirty::CONTROLS;
        }
        if self.erasing {
            self.erasing = false;
            self.sketch.end_erase();
            return Dirty::NONE;
        }
        match self.stroke.take() {
            Some(stroke) => {
                self.sketch.add(stroke);
                self.revision += 1;
                Dirty::PICTURE
            }
            None => Dirty::NONE,
        }
    }

    fn cancel_stroke(&mut self) -> Dirty {
        if self.erasing {
            self.erasing = false;
            self.sketch.end_erase();
        }
        if self.stroke.take().is_some() {
            Dirty::PICTURE
        } else {
            Dirty::NONE
        }
    }

    pub(crate) fn apply_crop(&mut self) -> Dirty {
        let Some(crop) = self.crop.take() else {
            return Dirty::NONE;
        };
        self.tool = self.ink;
        let bounds = self.sketch.crop_rect();
        if editor::usable(&crop.frame, &bounds) && self.sketch.crop(crop.frame) {
            self.revision += 1;
            let shown = self.sketch.crop_rect();
            self.view = editor::resized(
                self.view,
                &shown,
                self.fitted,
                self.view.width,
                self.view.height,
            );
            return Dirty::PICTURE;
        }
        Dirty::CONTROLS
    }

    fn undo(&mut self) -> Dirty {
        if self.ask.is_some() {
            return Dirty::NONE;
        }
        self.stroke = None;
        self.leave_crop();
        if self.sketch.undo() {
            self.revision += 1;
            Dirty::PICTURE
        } else {
            Dirty::CONTROLS
        }
    }

    fn redo(&mut self) -> Dirty {
        if self.ask.is_some() {
            return Dirty::NONE;
        }
        self.stroke = None;
        self.leave_crop();
        if self.sketch.redo() {
            self.revision += 1;
            Dirty::PICTURE
        } else {
            Dirty::CONTROLS
        }
    }

    fn zoom_at(&mut self, factor: f32, anchor: (f32, f32)) -> Dirty {
        if factor == 1.0 {
            return Dirty::NONE;
        }
        let bounds = self.sketch.crop_rect();
        let fit = editor::fit_scale(&bounds, self.view.width, self.view.height);
        let anchor = (anchor.0 * self.dpi, anchor.1 * self.dpi);
        self.view = editor::zoom(self.view, &bounds, fit, factor, anchor);
        self.fitted = false;
        Dirty::PICTURE
    }

    fn scroll(&mut self, dx: f32, dy: f32, shift: bool) -> Dirty {
        let bounds = self.sketch.crop_rect();
        let (dx, dy) = if shift {
            (if dx != 0.0 { dx } else { dy }, 0.0)
        } else {
            (dx, dy)
        };
        self.view = editor::pan(self.view, &bounds, dx * self.dpi, dy * self.dpi);
        Dirty::PICTURE
    }

    fn fit(&mut self) -> Dirty {
        let bounds = self.sketch.crop_rect();
        self.fitted = true;
        self.view = editor::fit(&bounds, self.view.width, self.view.height);
        Dirty::PICTURE
    }

    fn actual(&mut self) -> Dirty {
        let bounds = self.sketch.crop_rect();
        self.fitted = false;
        self.view = editor::actual(&bounds, self.view.width, self.view.height);
        Dirty::PICTURE
    }

    /// Draws a stroke through picture points with the tool's colour and width, as a press, moves
    /// and a release would.
    pub(crate) fn ink_stroke(&mut self, tool: Tool, points: &[(f32, f32)]) {
        let style = self.style(tool);
        let Some(pen) = tool.pen() else {
            return;
        };
        let color = editor::rgb(editor::colors(tool)[style.color]);
        let width = editor::widths(tool)[style.width];
        let points = points.iter().map(|&(x, y)| Point { x, y }).collect();
        self.sketch.add(Stroke {
            pen,
            color,
            width,
            points,
        });
        self.revision += 1;
    }

    /// Asks the question of a window closed with changes, as closing it does.
    pub(crate) fn ask_close(&mut self) {
        self.ask = Some(Ask::Close);
    }

    /// Shows the frame of a crop being chosen, as pressing the crop tool does.
    pub(crate) fn show_crop(&mut self, frame: Rect) {
        self.crop = Some(Crop { frame, drag: None });
        self.tool = Tool::Crop;
    }

    /// Shows another picture in this window, fitted, with no edits.
    fn replace(&mut self, picture: Picture) {
        self.sketch = Sketch::new(picture);
        self.stroke = None;
        self.erasing = false;
        if self.crop.take().is_some() {
            self.tool = self.ink;
        }
        self.fitted = true;
        self.revision += 1;
        self.ask = None;
        self.pending = None;
        let bounds = self.sketch.crop_rect();
        self.view = editor::fit(&bounds, self.view.width, self.view.height);
    }
}

fn with_editor<R>(f: impl FnOnce(&mut Editor) -> R) -> Option<R> {
    EDITOR.with_borrow_mut(|editor| editor.as_mut().map(f))
}

/// Opens `picture` in the editor. An editor with no changes takes it; one with changes asks first,
/// and the picture waits until the question is answered.
pub fn open(picture: Picture) {
    lock_foreground(false);
    let current = with_editor(|editor| (editor.window.clone_strong(), editor.sketch.is_dirty()));
    match current {
        Some((window, dirty)) => {
            match editor::opening(dirty) {
                Opening::Replace => {
                    with_editor(|editor| editor.replace(picture));
                    refresh(true);
                }
                Opening::Ask => {
                    with_editor(|editor| {
                        editor.pending = Some(picture);
                        editor.ask = Some(Ask::Replace);
                    });
                    refresh(false);
                }
            }
            present(&window);
        }
        None => {
            let Some(window) = create(picture) else {
                return;
            };
            present(&window);
        }
    }
}

fn create(picture: Picture) -> Option<SnipEditor> {
    let window = SnipEditor::new().ok()?;
    tex_platform::stop_raw_keyboard();
    passive::apply_theme(&window.global::<Tokens>(), &window.global::<Artwork>());
    wire(&window);
    let area = work_area_under_cursor();
    let scale = area.as_ref().map_or(1.0, |area| area.scale);
    let editor = Editor::new(window.clone_strong(), picture, scale);
    if let Some(area) = area {
        let monitor = (
            area.width as f32 / area.scale,
            area.height as f32 / area.scale,
        );
        let (width, height) = editor::window_size(monitor.0, monitor.1);
        window.window().set_size(LogicalSize::new(width, height));
        let (x, y) = centered_origin(&area, width, height);
        window.window().set_position(PhysicalPosition::new(x, y));
    }
    EDITOR.with_borrow_mut(|slot| *slot = Some(editor));
    Some(window)
}

/// Rounds the window and gives it the foreground. `false` while it has no handle, which a new
/// window only gets some milliseconds after it is shown.
fn bring_forward(window: &SnipEditor) -> bool {
    let Some(hwnd) = window_hwnd(window.window()) else {
        return false;
    };
    round_corners(hwnd);
    take_foreground(hwnd);
    true
}

fn present(window: &SnipEditor) {
    if window.show().is_err() {
        return;
    }
    if window.window().is_minimized() {
        window.window().set_minimized(false);
    }
    if !bring_forward(window) {
        let weak = window.as_weak();
        passive::settle(
            &FORWARD,
            move || weak.upgrade().is_none_or(|window| bring_forward(&window)),
            || {},
        );
    }
    sync_area();
}

fn wire(window: &SnipEditor) {
    frame::wire_frame!(window);
    window.window().on_close_requested(close_requested);
    window.window().on_winit_window_event(|_, event| {
        if matches!(
            event,
            WinitEvent::Resized(_) | WinitEvent::ScaleFactorChanged { .. }
        ) {
            let _ = slint::invoke_from_event_loop(sync_area);
        }
        EventResult::Propagate
    });
    window.on_tool_picked(|index| with_editor_changes(|e| e.set_tool(Tool::from_index(index))));
    window.on_color_picked(|index| with_editor_changes(|e| e.choose_color(index.max(0) as usize)));
    window.on_width_picked(|index| with_editor_changes(|e| e.choose_width(index.max(0) as usize)));
    window.on_undo_clicked(|| with_editor_changes(Editor::undo));
    window.on_redo_clicked(|| with_editor_changes(Editor::redo));
    window.on_copy_clicked(copy_picture);
    window.on_save_clicked(save);
    window.on_apply_crop(|| with_editor_changes(Editor::apply_crop));
    window.on_cancel_crop(|| with_editor_changes(Editor::cancel_crop));
    window.on_question(question);
    window.on_canvas_pressed(|x, y| with_editor_changes(|e| e.press(x, y)));
    window.on_canvas_moved(|x, y| {
        let dirty = with_editor(|e| e.move_to(x, y)).unwrap_or(Dirty::NONE);
        apply_dirty(dirty);
    });
    window.on_canvas_released(|| with_editor_changes(Editor::release));
    window.on_canvas_cancelled(|| with_editor_changes(Editor::release));
    window.on_area_changed(|| {
        let _ = slint::invoke_from_event_loop(sync_area);
    });
    window.on_wheel(|dx, dy, ctrl, shift, x, y| {
        let dirty = with_editor(|e| {
            if ctrl {
                let factor = (dy * ZOOM_PER_DELTA).clamp(-ZOOM_CAP, ZOOM_CAP).exp();
                e.zoom_at(factor, (x, y))
            } else {
                e.scroll(dx, dy, shift)
            }
        })
        .unwrap_or(Dirty::NONE);
        apply_dirty(dirty);
    });
    window.on_shortcut(|key, ctrl, shift, alt| shortcut(&key, ctrl, shift, alt));
}

fn close_requested() -> CloseRequestResponse {
    let asking = with_editor(|editor| {
        if !editor.sketch.is_dirty() {
            return false;
        }
        editor.pending = None;
        editor.ask = Some(Ask::Close);
        true
    });
    match asking {
        Some(true) => {
            refresh(false);
            CloseRequestResponse::KeepWindowShown
        }
        _ => {
            close_later();
            CloseRequestResponse::HideWindow
        }
    }
}

/// Closes the editor once the window's own callback has returned: the window is dropped here.
fn close_later() {
    let _ = slint::invoke_from_event_loop(close_now);
}

fn close_now() {
    let editor = EDITOR.with_borrow_mut(Option::take);
    if let Some(editor) = editor {
        let _ = editor.window.hide();
    }
}

/// Runs a change that needs the editor, then updates the window.
fn with_editor_changes(change: impl FnOnce(&mut Editor) -> Dirty) {
    let dirty = with_editor(change).unwrap_or(Dirty::NONE);
    apply_dirty(dirty);
}

fn apply_dirty(dirty: Dirty) {
    if dirty.picture {
        schedule_paint();
    } else if dirty.controls {
        refresh(false);
    }
}

/// Paints the picture at most once per turn of the event loop, however many changes came in.
fn schedule_paint() {
    let scheduled = with_editor(|editor| !std::mem::replace(&mut editor.painting, true));
    if scheduled == Some(true) {
        let _ = slint::invoke_from_event_loop(paint_queued);
    }
}

fn paint_queued() {
    with_editor(|editor| editor.painting = false);
    refresh(true);
}

/// Reads the canvas size and the window's scale, and repaints when they changed.
fn sync_area() {
    let Some(window) = with_editor(|editor| editor.window.clone_strong()) else {
        return;
    };
    let size = (window.get_area_width(), window.get_area_height());
    let dpi = window.window().scale_factor();
    let dirty = with_editor(|editor| editor.resize(size, dpi)).unwrap_or(Dirty::NONE);
    apply_dirty(dirty);
}

/// Sets the window's controls, and its picture when `paint` is true, from the editor's state.
fn refresh(paint: bool) {
    let update = with_editor(|editor| {
        let image = if paint { editor.paint() } else { None };
        (editor.window.clone_strong(), editor.controls(), image)
    });
    let Some((window, controls, image)) = update else {
        return;
    };
    apply(&window, &controls, image);
}

pub(crate) fn apply(window: &SnipEditor, controls: &Controls, image: Option<Image>) {
    window.set_tool(controls.tool);
    window.set_swatches(ModelRc::new(VecModel::from(controls.swatches.clone())));
    window.set_swatch(controls.swatch);
    window.set_width_step(controls.width_step);
    window.set_can_undo(controls.can_undo);
    window.set_can_redo(controls.can_redo);
    window.set_dirty(controls.dirty);
    window.set_cropping(controls.cropping);
    window.set_asking(controls.asking);
    window.set_status(SharedString::from(controls.status.as_str()));
    window.set_view_width(controls.view.0);
    window.set_view_height(controls.view.1);
    window.set_picture_x(controls.picture[0]);
    window.set_picture_y(controls.picture[1]);
    window.set_picture_width(controls.picture[2]);
    window.set_picture_height(controls.picture[3]);
    window.set_crop_shown(controls.crop.is_some());
    let [x, y, w, h] = controls.crop.unwrap_or([0.0; 4]);
    window.set_crop_x(x);
    window.set_crop_y(y);
    window.set_crop_width(w);
    window.set_crop_height(h);
    window.set_notice(controls.notice.0);
    window.set_notice_detail(SharedString::from(controls.notice.1.as_str()));
    if let Some(image) = image {
        window.set_picture(image);
    }
}

fn shortcut(key: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
    let Some(shortcut) = editor::shortcut(key, ctrl, shift, alt) else {
        return false;
    };
    match shortcut {
        Shortcut::Tool(tool) => with_editor_changes(|e| e.set_tool(tool)),
        Shortcut::Undo => with_editor_changes(Editor::undo),
        Shortcut::Redo => with_editor_changes(Editor::redo),
        Shortcut::Copy => copy_picture(),
        Shortcut::Save => save(),
        Shortcut::Fit => with_editor_changes(Editor::fit),
        Shortcut::Actual => with_editor_changes(Editor::actual),
        Shortcut::Enter => with_editor_changes(Editor::apply_crop),
        Shortcut::Escape => escape(),
    }
    true
}

/// Esc answers the question waiting, drops a stroke in progress or leaves the crop; otherwise it
/// closes the window, which asks first when there are changes.
fn escape() {
    if with_editor(|editor| editor.ask.is_some()) == Some(true) {
        question(2);
        return;
    }
    let dirty = with_editor(|editor| {
        if editor.stroke.is_some() || editor.erasing {
            editor.cancel_stroke()
        } else {
            editor.cancel_crop()
        }
    })
    .unwrap_or(Dirty::NONE);
    if dirty != Dirty::NONE {
        apply_dirty(dirty);
    } else if let Some(window) = with_editor(|editor| editor.window.clone_strong()) {
        window
            .window()
            .dispatch_event(slint::platform::WindowEvent::CloseRequested);
    }
}

/// The answer to the question the window asks: 0 copy, 1 discard, 2 cancel.
fn question(choice: i32) {
    let choice = match choice {
        0 => Choice::Copy,
        1 => Choice::Discard,
        _ => Choice::Cancel,
    };
    let Some(answer) =
        with_editor(|editor| editor.ask.map(|ask| editor::answer(ask, choice))).flatten()
    else {
        return;
    };
    match answer {
        Answer::Copy => copy_picture(),
        Answer::Now(next) => apply_next(next),
    }
}

/// Carries out what a question's outcome says.
fn apply_next(next: Next) {
    match next {
        Next::Keep => refresh(false),
        Next::Forget => {
            with_editor(|editor| {
                editor.ask = None;
                editor.pending = None;
            });
            refresh(false);
        }
        Next::Close => close_later(),
        Next::Load => {
            let loaded = with_editor(|editor| match editor.pending.take() {
                Some(picture) => {
                    editor.replace(picture);
                    true
                }
                None => false,
            });
            if loaded == Some(true) {
                refresh(true);
            }
        }
    }
}

/// Renders the picture and copies it on a thread. When the clipboard has it, the history gets it,
/// and a picture with no changes since the copy began is clean.
fn copy_picture() {
    let job = with_editor(|editor| {
        editor.copies += 1;
        editor.last_copy = editor.copies;
        (editor.copies, editor.revision, editor.sketch.render())
    });
    let Some((copy, revision, picture)) = job else {
        return;
    };
    let image = to_rgba(picture);
    let transparent = editor::has_transparency(&image.pixels);
    thread::spawn(move || {
        let result = snip_client::copy(&image, transparent).map(|()| image);
        let _ = slint::invoke_from_event_loop(move || copied(copy, revision, result));
    });
}

fn copied(copy: u64, revision: u64, result: io::Result<Rgba>) {
    let Ok(image) = result else {
        with_editor(|editor| editor.notice = Notice::Clipboard);
        refresh(false);
        return;
    };
    snip_client::send_copy(image, copy);
    let outcome = with_editor(|editor| {
        if editor::unchanged(revision, editor.revision) {
            editor.sketch.mark_clean();
        }
        editor.notice = Notice::None;
        let next = editor::settled(editor.ask, !editor.sketch.is_dirty());
        (next, editor.last_copy == copy)
    });
    let Some((next, current)) = outcome else {
        return;
    };
    if current {
        toast(0);
    }
    apply_next(next);
}

fn save() {
    let window = with_editor(|editor| {
        if editor.saving {
            return None;
        }
        editor.saving = true;
        Some(editor.window.clone_strong())
    })
    .flatten();
    let Some(window) = window else {
        return;
    };
    let prefix = window.get_file_prefix();
    let title = window.get_save_title();
    let filter = window.get_save_filter();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64);
    let name = editor::file_name(prefix.as_str(), local_time(now), editor::second_of(now));
    let owner = window_hwnd(window.window()).unwrap_or(0);
    pick_save(
        title.as_str(),
        filter.as_str(),
        &name,
        owner,
        |path: Option<PathBuf>| {
            let _ = slint::invoke_from_event_loop(move || save_chosen(path));
        },
    );
}

/// The dialog returned: the picture is rendered here, encoded and written on a thread.
fn save_chosen(path: Option<PathBuf>) {
    let Some(path) = path else {
        with_editor(|editor| editor.saving = false);
        return;
    };
    let job = with_editor(|editor| (editor.revision, editor.sketch.render()));
    let Some((revision, picture)) = job else {
        return;
    };
    let image = to_rgba(picture);
    thread::spawn(move || {
        let result = replace_file(&path, &encode_png(&image));
        let _ = slint::invoke_from_event_loop(move || saved(revision, result));
    });
}

fn saved(revision: u64, result: io::Result<()>) {
    let outcome = with_editor(|editor| {
        editor.saving = false;
        match result {
            Ok(()) => {
                if editor::unchanged(revision, editor.revision) {
                    editor.sketch.mark_clean();
                }
                editor.notice = Notice::None;
                Some(editor::settled(editor.ask, !editor.sketch.is_dirty()))
            }
            Err(error) => {
                editor.notice = Notice::Save(error.to_string());
                None
            }
        }
    })
    .flatten();
    match outcome {
        Some(next) => {
            toast(1);
            apply_next(next);
        }
        None => refresh(false),
    }
}

/// The history kept a copy the editor made (`saved` is its answer): when it did not keep it, the
/// footer says so, as long as the copy is the latest one.
pub fn not_saved(copy: u64) {
    if with_editor(|editor| editor.last_copy == copy) == Some(true) {
        toast(2);
    }
}

/// Shows a footer message: 0 copied, 1 saved, 2 copied but not kept in the history.
fn toast(kind: i32) {
    if let Some(window) = with_editor(|editor| editor.window.clone_strong()) {
        window.invoke_toast(kind);
    }
}

/// Runs `f` on the open editor's window, if there is one, outside the borrow.
pub fn each(mut f: impl FnMut(&SnipEditor)) {
    if let Some(window) = with_editor(|editor| editor.window.clone_strong()) {
        f(&window);
    }
}
