use std::cell::RefCell;
use std::io;
use std::mem::{size_of, zeroed};
use std::ptr;
use std::rc::Rc;

use tex_snip::{
    MIN_SELECTION, Picture, Rect, bounds, cut_lasso, label_origin, selection, window_at,
};
use windows_sys::Win32::Foundation::{
    BOOL, COLORREF, ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT,
    SIZE, TRUE, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    ALTERNATE, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CAPTUREBLT,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW,
    CreatePen, CreatePolygonRgn, CreateRectRgn, CreateSolidBrush, DEFAULT_CHARSET,
    DEFAULT_GUI_FONT, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, EndPaint, EnumDisplayMonitors, ExtSelectClipRgn,
    FF_DONTCARE, FW_SEMIBOLD, FillRect, GdiFlush, GetDC, GetRegionData, GetStockObject,
    GetTextExtentPoint32W, GetUpdateRgn, HBITMAP, HDC, HFONT, HGDIOBJ, HMONITOR, HRGN,
    IntersectClipRect, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, Polyline,
    RGN_AND, RGNDATA, ReleaseDC, RestoreDC, SRCCOPY, SaveDC, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT, UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_EXSTYLE, GWLP_USERDATA, GetCursorPos,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowThreadProcessId, HCURSOR, HTCLIENT, IDC_ARROW,
    IDC_CROSS, LoadCursorW, PostMessageW, RegisterClassW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOWNA, SWP_NOZORDER, SetCursor,
    SetWindowLongPtrW, ShowWindow, WA_INACTIVE, WINDOWPOS, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED,
    WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT,
    WM_RBUTTONUP, WM_SETCURSOR, WM_WINDOWPOSCHANGING, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const CLASS_NAME: &str = "TexSnipOverlay";
const SAMPLE: i32 = 2;
const REPEAT_BIT: isize = 1 << 30;
/// Posted to the overlay to take the foreground again: a passive window of Tex took it, or the
/// first try failed.
const WM_TAKE_BACK: u32 = WM_APP + 1;

/// Which part of the screen the next click takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnipMode {
    Rectangle,
    Freeform,
    Window,
}

/// Overlay colors as 0xRRGGBB: the outline, the label background and the label text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnipColors {
    pub line: u32,
    pub label: u32,
    pub label_ink: u32,
}

/// A captured area: `frame` is in screen coordinates and is the clipped area of `picture`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shot {
    pub picture: Picture,
    pub frame: Rect,
    pub freeform: bool,
}

/// What the overlay reports. `Done` and `Cancelled` are the last event of an overlay. A
/// `Cancelled` with `focus_lost` came from another window taking the focus, which the caller must
/// not take back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnipEvent {
    Dragging(bool),
    Mode(SnipMode),
    FullScreen,
    Done(Shot),
    Cancelled { focus_lost: bool },
}

/// The screen copied once, with its windows and monitors, dimmed for the overlay.
pub struct FrozenScreen {
    layout: Layout,
    light: Dib,
    dark: Dib,
}

impl FrozenScreen {
    /// Copies the virtual screen and lists the visible windows and monitors.
    pub fn take() -> io::Result<FrozenScreen> {
        let frame = virtual_frame()?;
        let light = Dib::new(frame.w, frame.h)?;
        copy_screen(&light, frame)?;
        let windows = crate::visible_windows();
        let monitors = monitor_frames();
        FrozenScreen::with_light(
            light,
            Layout {
                frame,
                monitors,
                windows,
            },
        )
    }

    /// A frozen screen made from pixels in memory: `bgrx` holds `frame` top-down, four bytes per
    /// pixel. Each monitor comes with its DPI (96 is 100%).
    #[doc(hidden)]
    pub fn from_bgrx(
        bgrx: &[u8],
        frame: Rect,
        windows: Vec<Rect>,
        monitors: Vec<(Rect, u32)>,
    ) -> io::Result<FrozenScreen> {
        let mut light = Dib::new(frame.w, frame.h)?;
        if bgrx.len() != light.bytes().len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the pixels do not match the frame",
            ));
        }
        light.bytes_mut().copy_from_slice(bgrx);
        FrozenScreen::with_light(
            light,
            Layout {
                frame,
                monitors,
                windows,
            },
        )
    }

    /// The frozen pixels of `part`, clipped to the screen.
    pub fn cut(&self, part: &Rect) -> Option<Picture> {
        Picture::from_bgrx(self.light.bytes(), &self.layout.frame, part)
    }

    fn with_light(light: Dib, layout: Layout) -> io::Result<FrozenScreen> {
        let mut dark = Dib::new(light.width, light.height)?;
        dim(light.pixels(), dark.pixels_mut());
        Ok(FrozenScreen {
            layout,
            light,
            dark,
        })
    }
}

/// A window with the frozen screen, shown over it until a click, a key or a focus change ends it.
/// Its `Done` and `Cancelled` events come once; drop the overlay from a later event-loop turn,
/// because the callback runs inside the window procedure.
pub struct SnipOverlay {
    hwnd: HWND,
}

impl SnipOverlay {
    pub fn open(
        screen: FrozenScreen,
        mode: SnipMode,
        colors: SnipColors,
        on_event: impl Fn(SnipEvent) + 'static,
    ) -> io::Result<SnipOverlay> {
        let frame = screen.layout.frame;
        let origin = (frame.x, frame.y);
        let state = State::new(screen, mode, colors, cursor_position())?;
        let hwnd = create_window(frame)?;
        let window = Rc::new(Window {
            origin,
            overlay: RefCell::new(Overlay {
                state,
                on_event: Rc::new(on_event),
                opened: false,
            }),
        });
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(window) as isize) };
        crate::set_transitions(hwnd as isize, false);
        unsafe {
            ShowWindow(hwnd, SW_SHOWNA);
            UpdateWindow(hwnd);
        }
        if !crate::take_foreground(hwnd as isize) {
            unsafe { PostMessageW(hwnd, WM_TAKE_BACK, 0, 0) };
        }
        if let Some(window) = window_of(hwnd) {
            window.overlay.borrow_mut().opened = true;
        }
        Ok(SnipOverlay { hwnd })
    }

    pub fn set_mode(&self, mode: SnipMode) {
        send(self.hwnd, Input::SetMode(mode));
    }

    /// Captures `part` (screen coordinates, clipped to the screen) and reports `Done`.
    pub fn finish(&self, part: Rect) {
        send(self.hwnd, Input::Finish(part));
    }

    pub fn window(&self) -> isize {
        self.hwnd as isize
    }
}

impl Drop for SnipOverlay {
    fn drop(&mut self) {
        let raw = unsafe { GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) };
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd);
        }
        if raw != 0 {
            drop(unsafe { Rc::from_raw(raw as *const Window) });
        }
    }
}

/// A frozen screen painted into memory, with no window: `snip_bench` times it, and the tests
/// compare its pictures.
#[doc(hidden)]
pub struct Offscreen {
    state: State,
    canvas: Dib,
}

impl Offscreen {
    pub fn new(screen: FrozenScreen, colors: SnipColors) -> io::Result<Offscreen> {
        let frame = screen.layout.frame;
        let state = State::new(screen, SnipMode::Rectangle, colors, (frame.x, frame.y))?;
        Ok(Offscreen {
            state,
            canvas: Dib::new(frame.w, frame.h)?,
        })
    }

    /// Drags a rectangle from `start` to `end` in screen coordinates and returns the area that
    /// changed, which `redraw` must paint.
    pub fn select(&mut self, start: (i32, i32), end: (i32, i32)) -> Vec<Rect> {
        let before = self.state.look();
        self.state.apply(Input::Down(start));
        self.state.apply(Input::Move(end));
        damage(&before, &self.state.look())
    }

    pub fn redraw(&mut self, dirty: &[Rect]) {
        let frame = self.state.screen.layout.frame;
        for area in dirty {
            compose(self.canvas.dc, (frame.x, frame.y), *area, &mut self.state);
        }
        unsafe { GdiFlush() };
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Layout {
    frame: Rect,
    monitors: Vec<(Rect, u32)>,
    windows: Vec<Rect>,
}

impl Layout {
    fn monitor_at(&self, point: (i32, i32)) -> Rect {
        self.monitors
            .iter()
            .map(|(area, _)| *area)
            .find(|area| area.contains(point))
            .unwrap_or(self.frame)
    }

    fn dpi_at(&self, point: (i32, i32)) -> u32 {
        self.monitors
            .iter()
            .find(|(area, _)| area.contains(point))
            .or_else(|| self.monitors.first())
            .map_or(96, |&(_, dpi)| dpi)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Escape,
    Mode(SnipMode),
    FullScreen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Input {
    Down((i32, i32)),
    Move((i32, i32)),
    Up((i32, i32)),
    RightUp,
    Key(Key),
    Lost,
    Activated(bool),
    Close,
    SetMode(SnipMode),
    Finish(Rect),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Effect {
    Dragging(bool),
    Mode(SnipMode),
    FullScreen,
    Done {
        area: Rect,
        lasso: Option<Vec<(i32, i32)>>,
    },
    Cancelled {
        focus_lost: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Press {
    start: (i32, i32),
    dragging: bool,
    path: Vec<(i32, i32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Shape {
    Nothing,
    Area(Rect),
    Path(Vec<(i32, i32)>),
}

/// The selection rules without any drawing: every input gives the effects it causes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Machine {
    mode: SnipMode,
    cursor: (i32, i32),
    press: Option<Press>,
    active_once: bool,
    closed: bool,
}

impl Machine {
    fn new(mode: SnipMode, cursor: (i32, i32)) -> Machine {
        Machine {
            mode,
            cursor,
            press: None,
            active_once: false,
            closed: false,
        }
    }

    fn shape(&self, layout: &Layout) -> Shape {
        match self.mode {
            SnipMode::Window => self.hover(layout).map_or(Shape::Nothing, Shape::Area),
            SnipMode::Rectangle => match &self.press {
                Some(press) if press.dragging => selection(press.start, self.cursor, &layout.frame)
                    .map_or(Shape::Nothing, Shape::Area),
                _ => Shape::Nothing,
            },
            SnipMode::Freeform => match &self.press {
                Some(press) if press.dragging && press.path.len() >= 2 => {
                    Shape::Path(press.path.clone())
                }
                _ => Shape::Nothing,
            },
        }
    }

    fn hover(&self, layout: &Layout) -> Option<Rect> {
        window_at(&layout.windows, self.cursor)
            .and_then(|index| layout.windows[index].intersect(&layout.frame))
            .or_else(|| {
                layout
                    .monitors
                    .iter()
                    .find(|(area, _)| area.contains(self.cursor))
                    .and_then(|(area, _)| area.intersect(&layout.frame))
            })
    }

    fn input(&mut self, layout: &Layout, input: Input) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.closed {
            return out;
        }
        match input {
            Input::Down(point) => {
                self.cursor = point;
                self.press = Some(Press {
                    start: point,
                    dragging: false,
                    path: vec![point],
                });
            }
            Input::Move(point) => {
                self.cursor = point;
                self.drag(point, &mut out);
            }
            Input::Up(point) => {
                self.cursor = point;
                self.release(layout, point, &mut out);
            }
            Input::RightUp | Input::Key(Key::Escape) | Input::Close => self.cancel(false, &mut out),
            Input::Key(Key::Mode(mode)) => {
                self.stop_drag(&mut out);
                self.mode = mode;
                out.push(Effect::Mode(mode));
            }
            Input::Key(Key::FullScreen) => out.push(Effect::FullScreen),
            Input::SetMode(mode) => {
                self.stop_drag(&mut out);
                self.mode = mode;
            }
            Input::Lost => self.stop_drag(&mut out),
            Input::Activated(true) => self.active_once = true,
            Input::Activated(false) => {
                if self.active_once {
                    self.cancel(true, &mut out);
                }
            }
            Input::Finish(part) => match part.intersect(&layout.frame) {
                Some(area) => self.finish(area, None, &mut out),
                None => self.cancel(false, &mut out),
            },
        }
        out
    }

    fn drag(&mut self, point: (i32, i32), out: &mut Vec<Effect>) {
        if self.mode == SnipMode::Window {
            return;
        }
        let mode = self.mode;
        let Some(press) = self.press.as_mut() else {
            return;
        };
        if !press.dragging {
            if !apart(press.start, point, MIN_SELECTION) {
                return;
            }
            press.dragging = true;
            out.push(Effect::Dragging(true));
        }
        if mode == SnipMode::Freeform
            && press
                .path
                .last()
                .is_none_or(|last| apart(*last, point, SAMPLE))
        {
            press.path.push(point);
        }
    }

    fn release(&mut self, layout: &Layout, point: (i32, i32), out: &mut Vec<Effect>) {
        let Some(press) = self.press.take() else {
            return;
        };
        match self.mode {
            SnipMode::Window => {
                if let Some(area) = self.hover(layout) {
                    self.finish(area, None, out);
                }
            }
            SnipMode::Rectangle if press.dragging => {
                match selection(press.start, point, &layout.frame) {
                    Some(area) => self.finish(area, None, out),
                    None => out.push(Effect::Dragging(false)),
                }
            }
            SnipMode::Freeform if press.dragging => {
                match bounds(&press.path).intersect(&layout.frame) {
                    Some(area)
                        if press.path.len() >= 3
                            && area.w >= MIN_SELECTION
                            && area.h >= MIN_SELECTION =>
                    {
                        self.finish(area, Some(press.path), out);
                    }
                    _ => out.push(Effect::Dragging(false)),
                }
            }
            _ => {}
        }
    }

    fn finish(&mut self, area: Rect, lasso: Option<Vec<(i32, i32)>>, out: &mut Vec<Effect>) {
        self.press = None;
        self.closed = true;
        out.push(Effect::Done { area, lasso });
    }

    fn cancel(&mut self, focus_lost: bool, out: &mut Vec<Effect>) {
        self.stop_drag(out);
        self.closed = true;
        out.push(Effect::Cancelled { focus_lost });
    }

    fn stop_drag(&mut self, out: &mut Vec<Effect>) {
        let dragging = self.press.take().is_some_and(|press| press.dragging);
        if dragging {
            out.push(Effect::Dragging(false));
        }
    }
}

fn apart(a: (i32, i32), b: (i32, i32), by: i32) -> bool {
    let dx = a.0.saturating_sub(b.0).saturating_abs();
    let dy = a.1.saturating_sub(b.1).saturating_abs();
    dx.max(dy) >= by
}

/// The machine, the metrics of the DPI under the selection and the frozen pixels.
struct State {
    screen: FrozenScreen,
    machine: Machine,
    colors: SnipColors,
    metrics: Metrics,
    back: Option<Dib>,
}

impl State {
    fn new(
        screen: FrozenScreen,
        mode: SnipMode,
        colors: SnipColors,
        cursor: (i32, i32),
    ) -> io::Result<State> {
        let metrics = Metrics::new(screen.layout.dpi_at(cursor))?;
        Ok(State {
            screen,
            machine: Machine::new(mode, cursor),
            colors,
            metrics,
            back: None,
        })
    }

    fn apply(&mut self, input: Input) -> Vec<Effect> {
        let effects = self.machine.input(&self.screen.layout, input);
        self.sync_metrics();
        effects
    }

    fn sync_metrics(&mut self) {
        let anchor = match self.machine.shape(&self.screen.layout) {
            Shape::Area(area) => center(&area),
            _ => self.machine.cursor,
        };
        let dpi = self.screen.layout.dpi_at(anchor);
        if dpi != self.metrics.dpi
            && let Ok(metrics) = Metrics::new(dpi)
        {
            self.metrics = metrics;
        }
    }

    fn label(&self, shape: &Shape) -> Option<(Vec<u16>, Rect)> {
        let Shape::Area(area) = shape else {
            return None;
        };
        if self.machine.mode != SnipMode::Rectangle {
            return None;
        }
        let text: Vec<u16> = format!("{} × {}", area.w, area.h).encode_utf16().collect();
        let (text_w, text_h) = self.metrics.text_size(&text)?;
        let (pad_x, pad_y) = self.metrics.padding();
        let size = (text_w + 2 * pad_x, text_h + 2 * pad_y);
        let screen = self.screen.layout.monitor_at(center(area));
        let (x, y) = label_origin(area, size, &screen);
        Some((
            text,
            Rect {
                x,
                y,
                w: size.0,
                h: size.1,
            },
        ))
    }

    fn look(&self) -> Look {
        let shape = self.machine.shape(&self.screen.layout);
        let label = self.label(&shape).map(|(_, area)| area);
        Look {
            shape,
            label,
            outline: self.metrics.outline(),
        }
    }

    fn event(&self, effect: Effect) -> SnipEvent {
        match effect {
            Effect::Dragging(active) => SnipEvent::Dragging(active),
            Effect::Mode(mode) => SnipEvent::Mode(mode),
            Effect::FullScreen => SnipEvent::FullScreen,
            Effect::Cancelled { focus_lost } => SnipEvent::Cancelled { focus_lost },
            Effect::Done { area, lasso } => shot(&self.screen, area, lasso.as_deref())
                .map_or(SnipEvent::Cancelled { focus_lost: false }, SnipEvent::Done),
        }
    }
}

/// What the overlay paints at one moment: the input of [`damage`].
#[derive(Debug, Clone, PartialEq, Eq)]
struct Look {
    shape: Shape,
    label: Option<Rect>,
    outline: i32,
}

/// The areas whose pixels can differ between two looks. Inside the selection both looks paint the
/// clear picture, so that part is left out unless a label sits there.
fn damage(before: &Look, after: &Look) -> Vec<Rect> {
    if before == after {
        return Vec::new();
    }
    let union = cover(before).union(&cover(after));
    if union.is_empty() {
        return Vec::new();
    }
    let keep = match (clear(before), clear(after)) {
        (Some(a), Some(b)) => a.intersect(&b),
        _ => None,
    };
    let mut areas = match keep {
        Some(keep) => bands(union, keep),
        None => vec![union],
    };
    areas.extend(before.label);
    areas.extend(after.label);
    areas
}

fn cover(look: &Look) -> Rect {
    let body = match &look.shape {
        Shape::Nothing => Rect::default(),
        Shape::Area(area) => *area,
        Shape::Path(points) => bounds(points).inflate(look.outline),
    };
    body.union(&look.label.unwrap_or_default())
}

fn clear(look: &Look) -> Option<Rect> {
    match &look.shape {
        Shape::Area(area) => {
            let inside = area.inflate(-look.outline);
            (!inside.is_empty()).then_some(inside)
        }
        _ => None,
    }
}

/// The picture of `area`, cut to the lasso when there is one.
fn shot(screen: &FrozenScreen, area: Rect, lasso: Option<&[(i32, i32)]>) -> Option<Shot> {
    let frame = area.intersect(&screen.layout.frame)?;
    let mut picture = screen.cut(&frame)?;
    if let Some(points) = lasso {
        cut_lasso(&mut picture, (frame.x, frame.y), points);
    }
    Some(Shot {
        picture,
        frame,
        freeform: lasso.is_some(),
    })
}

/// Paints the part `dirty` (screen coordinates) of the overlay into `target`, whose pixel (0, 0)
/// is screen point `target_origin`. The picture is composed in a memory bitmap the size of
/// `dirty` and then copied, which is also what the window does on each paint.
fn compose(target: HDC, target_origin: (i32, i32), dirty: Rect, state: &mut State) {
    let Some(dirty) = dirty.intersect(&state.screen.layout.frame) else {
        return;
    };
    if !ensure_back(&mut state.back, dirty.w, dirty.h) {
        return;
    }
    let Some(back) = state.back.as_ref() else {
        return;
    };
    let back_dc = back.dc;
    paint(back_dc, (dirty.x, dirty.y), &dirty, state);
    unsafe {
        BitBlt(
            target,
            dirty.x - target_origin.0,
            dirty.y - target_origin.1,
            dirty.w,
            dirty.h,
            back_dc,
            0,
            0,
            SRCCOPY,
        )
    };
}

fn ensure_back(back: &mut Option<Dib>, width: i32, height: i32) -> bool {
    let fits = back
        .as_ref()
        .is_some_and(|dib| dib.width >= width && dib.height >= height);
    if fits {
        return true;
    }
    let (old_width, old_height) = back.as_ref().map_or((0, 0), |dib| (dib.width, dib.height));
    match Dib::new(old_width.max(width), old_height.max(height)) {
        Ok(dib) => {
            *back = Some(dib);
            true
        }
        Err(_) => false,
    }
}

/// Draws the overlay into `dc`, whose pixel (0, 0) is screen point `origin`, and touches only
/// `dirty`: the dimmed screen, the clear selection, the outline and the label.
fn paint(dc: HDC, origin: (i32, i32), dirty: &Rect, state: &State) {
    let frame = state.screen.layout.frame;
    let Some(dirty) = dirty.intersect(&frame) else {
        return;
    };
    let shape = state.machine.shape(&state.screen.layout);
    let label = state.label(&shape);
    let outline = state.metrics.outline();
    let line = colorref(state.colors.line);
    let (light, dark) = (&state.screen.light, &state.screen.dark);
    let line_brush = owned(unsafe { CreateSolidBrush(line) });
    let line_pen = owned(unsafe { CreatePen(PS_SOLID, outline, line) });
    let label_brush = label
        .as_ref()
        .and_then(|_| owned(unsafe { CreateSolidBrush(colorref(state.colors.label)) }));
    let region = match &shape {
        Shape::Path(points) if points.len() >= 3 => polygon_region(points, origin),
        _ => None,
    };
    unsafe {
        let saved = SaveDC(dc);
        let clip = offset(dirty, origin);
        IntersectClipRect(dc, clip.x, clip.y, clip.x + clip.w, clip.y + clip.h);
        match &shape {
            Shape::Nothing => copy(dc, origin, dark, frame, dirty),
            Shape::Area(area) => {
                for band in bands(dirty, *area) {
                    copy(dc, origin, dark, frame, band);
                }
                if let Some(clear) = area.intersect(&dirty) {
                    copy(dc, origin, light, frame, clear);
                }
            }
            Shape::Path(points) => {
                copy(dc, origin, dark, frame, dirty);
                if let (Some(region), Some(clear)) = (&region, bounds(points).intersect(&dirty)) {
                    let inner = SaveDC(dc);
                    ExtSelectClipRgn(dc, region.0, RGN_AND);
                    copy(dc, origin, light, frame, clear);
                    RestoreDC(dc, inner);
                }
            }
        }
        if let (Shape::Area(area), Some(brush)) = (&shape, &line_brush) {
            for band in bands(*area, area.inflate(-outline)) {
                FillRect(dc, &native(offset(band, origin)), brush.0);
            }
        }
        if let (Shape::Path(points), Some(pen)) = (&shape, &line_pen)
            && points.len() >= 2
        {
            SelectObject(dc, pen.0);
            let closed: Vec<POINT> = points
                .iter()
                .chain(points.first())
                .map(|&(x, y)| POINT {
                    x: x - origin.0,
                    y: y - origin.1,
                })
                .collect();
            Polyline(dc, closed.as_ptr(), closed.len() as i32);
        }
        if let (Some((text, area)), Some(brush)) = (label, label_brush) {
            FillRect(dc, &native(offset(area, origin)), brush.0);
            SelectObject(dc, state.metrics.font);
            SetTextColor(dc, colorref(state.colors.label_ink));
            SetBkMode(dc, TRANSPARENT as i32);
            let mut text_area = native(offset(area, origin));
            DrawTextW(
                dc,
                text.as_ptr(),
                text.len() as i32,
                &mut text_area,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
        RestoreDC(dc, saved);
    }
}

fn copy(dc: HDC, origin: (i32, i32), source: &Dib, frame: Rect, area: Rect) {
    unsafe {
        BitBlt(
            dc,
            area.x - origin.0,
            area.y - origin.1,
            area.w,
            area.h,
            source.dc,
            area.x - frame.x,
            area.y - frame.y,
            SRCCOPY,
        )
    };
}

fn polygon_region(points: &[(i32, i32)], origin: (i32, i32)) -> Option<Gdi> {
    let corners: Vec<POINT> = points
        .iter()
        .map(|&(x, y)| POINT {
            x: x - origin.0,
            y: y - origin.1,
        })
        .collect();
    owned(unsafe { CreatePolygonRgn(corners.as_ptr(), corners.len() as i32, ALTERNATE) })
}

/// The parts of `outer` that `hole` does not cover, as at most four rectangles.
fn bands(outer: Rect, hole: Rect) -> Vec<Rect> {
    let Some(hole) = hole.intersect(&outer) else {
        return vec![outer];
    };
    let outer_right = outer.x + outer.w;
    let outer_bottom = outer.y + outer.h;
    let hole_right = hole.x + hole.w;
    let hole_bottom = hole.y + hole.h;
    [
        Rect {
            x: outer.x,
            y: outer.y,
            w: outer.w,
            h: hole.y - outer.y,
        },
        Rect {
            x: outer.x,
            y: hole_bottom,
            w: outer.w,
            h: outer_bottom - hole_bottom,
        },
        Rect {
            x: outer.x,
            y: hole.y,
            w: hole.x - outer.x,
            h: hole.h,
        },
        Rect {
            x: hole_right,
            y: hole.y,
            w: outer_right - hole_right,
            h: hole.h,
        },
    ]
    .into_iter()
    .filter(|area| !area.is_empty())
    .collect()
}

/// Halves every channel: the veil over the frozen screen.
fn dim(source: &[u32], target: &mut [u32]) {
    for (out, pixel) in target.iter_mut().zip(source) {
        *out = (pixel >> 1) & 0x007f_7f7f;
    }
}

fn colorref(rgb: u32) -> COLORREF {
    ((rgb & 0xff) << 16) | (rgb & 0xff00) | ((rgb >> 16) & 0xff)
}

fn center(area: &Rect) -> (i32, i32) {
    (area.x + area.w / 2, area.y + area.h / 2)
}

fn offset(area: Rect, origin: (i32, i32)) -> Rect {
    Rect {
        x: area.x - origin.0,
        y: area.y - origin.1,
        w: area.w,
        h: area.h,
    }
}

fn native(area: Rect) -> RECT {
    RECT {
        left: area.x,
        top: area.y,
        right: area.x + area.w,
        bottom: area.y + area.h,
    }
}

/// A 32-bit top-down DIB section with its own memory DC.
struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u32,
    width: i32,
    height: i32,
}

impl Dib {
    fn new(width: i32, height: i32) -> io::Result<Dib> {
        if width <= 0 || height <= 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty picture"));
        }
        let mut info: BITMAPINFO = unsafe { zeroed() };
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..unsafe { zeroed() }
        };
        let dc = unsafe { CreateCompatibleDC(ptr::null_mut()) };
        if dc.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut bits = ptr::null_mut();
        let bitmap =
            unsafe { CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0) };
        if bitmap.is_null() || bits.is_null() {
            let error = io::Error::last_os_error();
            unsafe { DeleteDC(dc) };
            return Err(error);
        }
        unsafe { SelectObject(dc, bitmap) };
        Ok(Dib {
            dc,
            bitmap,
            bits: bits.cast(),
            width,
            height,
        })
    }

    fn len(&self) -> usize {
        self.width as usize * self.height as usize
    }

    fn pixels(&self) -> &[u32] {
        unsafe { std::slice::from_raw_parts(self.bits, self.len()) }
    }

    fn pixels_mut(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.len()) }
    }

    fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.bits.cast::<u8>(), self.len() * 4) }
    }

    fn bytes_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.bits.cast::<u8>(), self.len() * 4) }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

/// Frees a GDI object when dropped; it must not be selected in a DC at that point.
struct Gdi(HGDIOBJ);

impl Drop for Gdi {
    fn drop(&mut self) {
        unsafe { DeleteObject(self.0) };
    }
}

fn owned(handle: HGDIOBJ) -> Option<Gdi> {
    (!handle.is_null()).then_some(Gdi(handle))
}

/// The font and the DPI metrics of the monitor under the selection.
struct Metrics {
    dpi: u32,
    font: HFONT,
    measure: Dib,
}

impl Metrics {
    fn new(dpi: u32) -> io::Result<Metrics> {
        let height = -((12.0 * dpi as f32 / 96.0).round() as i32);
        let face: Vec<u16> = "Segoe UI".encode_utf16().chain(Some(0)).collect();
        let font = unsafe {
            CreateFontW(
                height,
                0,
                0,
                0,
                FW_SEMIBOLD as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                CLEARTYPE_QUALITY as u32,
                (DEFAULT_PITCH | FF_DONTCARE) as u32,
                face.as_ptr(),
            )
        };
        if font.is_null() {
            return Err(io::Error::other("could not create the label font"));
        }
        let measure = match Dib::new(1, 1) {
            Ok(measure) => measure,
            Err(error) => {
                unsafe { DeleteObject(font) };
                return Err(error);
            }
        };
        unsafe { SelectObject(measure.dc, font) };
        Ok(Metrics { dpi, font, measure })
    }

    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    fn outline(&self) -> i32 {
        ((2.0 * self.scale()).round() as i32).max(1)
    }

    fn padding(&self) -> (i32, i32) {
        (
            (8.0 * self.scale()).round() as i32,
            (4.0 * self.scale()).round() as i32,
        )
    }

    fn text_size(&self, text: &[u16]) -> Option<(i32, i32)> {
        let mut size = SIZE { cx: 0, cy: 0 };
        let measured = unsafe {
            GetTextExtentPoint32W(self.measure.dc, text.as_ptr(), text.len() as i32, &mut size)
        };
        (measured != 0).then_some((size.cx, size.cy))
    }
}

impl Drop for Metrics {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.measure.dc, GetStockObject(DEFAULT_GUI_FONT));
            DeleteObject(self.font);
        }
    }
}

struct Overlay {
    state: State,
    on_event: Rc<dyn Fn(SnipEvent)>,
    opened: bool,
}

/// What the window procedure reaches through the window's user data.
struct Window {
    origin: (i32, i32),
    overlay: RefCell<Overlay>,
}

fn window_of(hwnd: HWND) -> Option<Rc<Window>> {
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const Window;
    if raw.is_null() {
        return None;
    }
    unsafe {
        Rc::increment_strong_count(raw);
        Some(Rc::from_raw(raw))
    }
}

fn send(hwnd: HWND, input: Input) {
    if let Some(window) = window_of(hwnd) {
        dispatch(hwnd, &window, input);
    }
}

/// Feeds one input to the machine and then applies its effects, with no borrow held, since the
/// capture, the window and the callback send messages back to the window procedure.
fn dispatch(hwnd: HWND, window: &Window, input: Input) {
    let capture = match input {
        Input::Down(_) => Some(true),
        Input::Up(_) | Input::RightUp => Some(false),
        _ => None,
    };
    let Ok(mut overlay) = window.overlay.try_borrow_mut() else {
        return;
    };
    let mode = overlay.state.machine.mode;
    let before = overlay.state.look();
    let from_key = matches!(input, Input::Key(_));
    let effects = overlay.state.apply(input);
    let mode_now = overlay.state.machine.mode;
    let mode_changed = mode_now != mode;
    let areas = if mode_changed {
        vec![overlay.state.screen.layout.frame]
    } else {
        damage(&before, &overlay.state.look())
    };
    let events: Vec<SnipEvent> = effects
        .into_iter()
        .map(|effect| overlay.state.event(effect))
        .collect();
    let emit = Rc::clone(&overlay.on_event);
    drop(overlay);
    let terminal = events
        .iter()
        .any(|event| matches!(event, SnipEvent::Done(_) | SnipEvent::Cancelled { .. }));
    unsafe {
        if capture == Some(true) {
            SetCapture(hwnd);
        }
        if capture == Some(false) || terminal {
            ReleaseCapture();
        }
        if terminal {
            ShowWindow(hwnd, SW_HIDE);
        } else {
            for area in areas {
                InvalidateRect(hwnd, &native(offset(area, window.origin)), 0);
            }
        }
        if mode_changed && from_key {
            SetCursor(cursor_for(mode_now));
        }
    }
    for event in events {
        emit(event);
    }
}

fn paint_window(hwnd: HWND, window: &Window) {
    let mut areas = update_areas(hwnd, window.origin);
    let mut info: PAINTSTRUCT = unsafe { zeroed() };
    let hdc = unsafe { BeginPaint(hwnd, &mut info) };
    if areas.is_empty() {
        let area = info.rcPaint;
        areas.push(Rect {
            x: area.left + window.origin.0,
            y: area.top + window.origin.1,
            w: area.right - area.left,
            h: area.bottom - area.top,
        });
    }
    if let Ok(mut overlay) = window.overlay.try_borrow_mut() {
        for area in areas {
            compose(hdc, window.origin, area, &mut overlay.state);
        }
    }
    unsafe { EndPaint(hwnd, &info) };
}

/// The rectangles of the update region, in screen coordinates. Read before `BeginPaint`, which
/// validates the region, so each damaged rectangle is composed on its own and not their bounds.
fn update_areas(hwnd: HWND, origin: (i32, i32)) -> Vec<Rect> {
    let Some(region) = owned(unsafe { CreateRectRgn(0, 0, 0, 0) }) else {
        return Vec::new();
    };
    unsafe { GetUpdateRgn(hwnd, region.0, 0) };
    region_areas(region.0, origin)
}

/// The rectangles of `region`, moved by `origin`.
fn region_areas(region: HRGN, origin: (i32, i32)) -> Vec<Rect> {
    let size = unsafe { GetRegionData(region, 0, ptr::null_mut()) } as usize;
    if size == 0 {
        return Vec::new();
    }
    let mut words = vec![0u32; size.div_ceil(4)];
    let written =
        unsafe { GetRegionData(region, size as u32, words.as_mut_ptr().cast::<RGNDATA>()) };
    if written == 0 || words.len() < 8 {
        return Vec::new();
    }
    let count = words[2] as usize;
    (0..count)
        .filter_map(|index| {
            let rect = words.get(8 + index * 4..12 + index * 4)?;
            let (left, top) = (rect[0] as i32, rect[1] as i32);
            let (right, bottom) = (rect[2] as i32, rect[3] as i32);
            Some(Rect {
                x: left + origin.0,
                y: top + origin.1,
                w: right - left,
                h: bottom - top,
            })
        })
        .collect()
}

/// Whether `other` is a passive window of this process, such as the bar: a click on it takes the
/// activation although it asks not to have it, and must not end the capture.
fn is_companion(other: HWND) -> bool {
    if other.is_null() {
        return false;
    }
    let mut process = 0u32;
    unsafe {
        GetWindowThreadProcessId(other, &mut process);
        process == GetCurrentProcessId()
            && GetWindowLongPtrW(other, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE != 0
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(window) = window_of(hwnd) else {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    };
    match message {
        WM_PAINT => {
            paint_window(hwnd, &window);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_LBUTTONDOWN => dispatch(hwnd, &window, Input::Down(point(&window, lparam))),
        WM_MOUSEMOVE => dispatch(hwnd, &window, Input::Move(point(&window, lparam))),
        WM_LBUTTONUP => dispatch(hwnd, &window, Input::Up(point(&window, lparam))),
        WM_RBUTTONUP => dispatch(hwnd, &window, Input::RightUp),
        WM_KEYDOWN => {
            if let Some(key) = key_of(wparam, lparam) {
                dispatch(hwnd, &window, Input::Key(key));
            }
        }
        WM_CAPTURECHANGED => dispatch(hwnd, &window, Input::Lost),
        WM_ACTIVATE => {
            let active = (wparam & 0xffff) as u32 != WA_INACTIVE;
            if !active && is_companion(lparam as HWND) {
                unsafe { PostMessageW(hwnd, WM_TAKE_BACK, 0, 0) };
            } else {
                dispatch(hwnd, &window, Input::Activated(active));
            }
        }
        WM_TAKE_BACK => {
            if !crate::take_foreground(hwnd as isize) {
                dispatch(hwnd, &window, Input::Activated(false));
            }
            return 0;
        }
        WM_CLOSE => {
            dispatch(hwnd, &window, Input::Close);
            return 0;
        }
        WM_SETCURSOR if (lparam & 0xffff) as u32 == HTCLIENT => {
            let mode = window
                .overlay
                .try_borrow()
                .map_or(SnipMode::Rectangle, |overlay| overlay.state.machine.mode);
            unsafe { SetCursor(cursor_for(mode)) };
            return 1;
        }
        WM_WINDOWPOSCHANGING => {
            let opened = window
                .overlay
                .try_borrow()
                .is_ok_and(|overlay| overlay.opened);
            if opened {
                unsafe { (*(lparam as *mut WINDOWPOS)).flags |= SWP_NOZORDER };
            }
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn point(window: &Window, lparam: LPARAM) -> (i32, i32) {
    let x = (lparam & 0xffff) as u16 as i16 as i32;
    let y = ((lparam >> 16) & 0xffff) as u16 as i16 as i32;
    (x + window.origin.0, y + window.origin.1)
}

fn key_of(wparam: WPARAM, lparam: LPARAM) -> Option<Key> {
    if lparam & REPEAT_BIT != 0 {
        return None;
    }
    match wparam as u16 {
        VK_ESCAPE => Some(Key::Escape),
        0x31 => Some(Key::Mode(SnipMode::Rectangle)),
        0x32 => Some(Key::Mode(SnipMode::Freeform)),
        0x33 => Some(Key::Mode(SnipMode::Window)),
        0x34 => Some(Key::FullScreen),
        _ => None,
    }
}

fn cursor_for(mode: SnipMode) -> HCURSOR {
    let id = if mode == SnipMode::Window {
        IDC_ARROW
    } else {
        IDC_CROSS
    };
    unsafe { LoadCursorW(ptr::null_mut(), id) }
}

fn create_window(frame: Rect) -> io::Result<HWND> {
    let class: Vec<u16> = CLASS_NAME.encode_utf16().chain(Some(0)).collect();
    let instance = unsafe { GetModuleHandleW(ptr::null()) };
    let mut class_info: WNDCLASSW = unsafe { zeroed() };
    class_info.lpfnWndProc = Some(window_proc);
    class_info.hInstance = instance;
    class_info.lpszClassName = class.as_ptr();
    if unsafe { RegisterClassW(&class_info) } == 0
        && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS
    {
        return Err(io::Error::last_os_error());
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            ptr::null(),
            WS_POPUP,
            frame.x,
            frame.y,
            frame.w,
            frame.h,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(hwnd)
    }
}

fn cursor_position() -> (i32, i32) {
    let mut point = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut point) };
    (point.x, point.y)
}

fn virtual_frame() -> io::Result<Rect> {
    let metric = |index| unsafe { GetSystemMetrics(index) };
    let frame = Rect {
        x: metric(SM_XVIRTUALSCREEN),
        y: metric(SM_YVIRTUALSCREEN),
        w: metric(SM_CXVIRTUALSCREEN),
        h: metric(SM_CYVIRTUALSCREEN),
    };
    if frame.is_empty() {
        Err(io::Error::other("no screen to freeze"))
    } else {
        Ok(frame)
    }
}

fn copy_screen(target: &Dib, frame: Rect) -> io::Result<()> {
    let screen = unsafe { GetDC(ptr::null_mut()) };
    if screen.is_null() {
        return Err(io::Error::other("no screen to copy"));
    }
    let copied = unsafe {
        BitBlt(
            target.dc,
            0,
            0,
            frame.w,
            frame.h,
            screen,
            frame.x,
            frame.y,
            SRCCOPY | CAPTUREBLT,
        )
    };
    unsafe { ReleaseDC(ptr::null_mut(), screen) };
    if copied == 0 {
        return Err(io::Error::last_os_error());
    }
    unsafe { GdiFlush() };
    Ok(())
}

fn monitor_frames() -> Vec<(Rect, u32)> {
    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _: HDC,
        area: *mut RECT,
        list: LPARAM,
    ) -> BOOL {
        let area = unsafe { *area };
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
        let frame = Rect {
            x: area.left,
            y: area.top,
            w: area.right - area.left,
            h: area.bottom - area.top,
        };
        unsafe { &mut *(list as *mut Vec<(Rect, u32)>) }.push((frame, dpi_x));
        TRUE
    }
    let mut list: Vec<(Rect, u32)> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            ptr::null_mut(),
            ptr::null(),
            Some(collect),
            &mut list as *mut Vec<(Rect, u32)> as LPARAM,
        )
    };
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLORS: SnipColors = SnipColors {
        line: 0x002f_6bff,
        label: 0x1a1a1a,
        label_ink: 0xffffff,
    };

    fn desk() -> Layout {
        Layout {
            frame: Rect {
                x: -1920,
                y: 0,
                w: 3840,
                h: 1080,
            },
            monitors: vec![
                (
                    Rect {
                        x: -1920,
                        y: 0,
                        w: 1920,
                        h: 1080,
                    },
                    96,
                ),
                (
                    Rect {
                        x: 0,
                        y: 0,
                        w: 1920,
                        h: 1080,
                    },
                    144,
                ),
            ],
            windows: vec![
                Rect {
                    x: 50,
                    y: 50,
                    w: 100,
                    h: 100,
                },
                Rect {
                    x: 0,
                    y: 0,
                    w: 400,
                    h: 400,
                },
            ],
        }
    }

    fn feed(
        machine: &mut Machine,
        layout: &Layout,
        inputs: impl IntoIterator<Item = Input>,
    ) -> Vec<Effect> {
        inputs
            .into_iter()
            .flat_map(|input| machine.input(layout, input))
            .collect()
    }

    fn rectangle() -> Machine {
        Machine::new(SnipMode::Rectangle, (0, 0))
    }

    #[test]
    fn a_click_under_three_pixels_keeps_the_tool_open() {
        let layout = desk();
        let mut machine = rectangle();
        assert!(
            feed(
                &mut machine,
                &layout,
                [
                    Input::Down((100, 100)),
                    Input::Move((102, 102)),
                    Input::Up((102, 102)),
                ],
            )
            .is_empty()
        );
        assert_eq!(
            feed(
                &mut machine,
                &layout,
                [
                    Input::Down((200, 200)),
                    Input::Move((260, 240)),
                    Input::Up((260, 240)),
                ],
            ),
            vec![
                Effect::Dragging(true),
                Effect::Done {
                    area: Rect {
                        x: 200,
                        y: 200,
                        w: 60,
                        h: 40,
                    },
                    lasso: None,
                },
            ]
        );
    }

    #[test]
    fn a_drag_up_and_left_gives_the_same_area_as_down_and_right() {
        let layout = desk();
        let expected = Effect::Done {
            area: Rect {
                x: 100,
                y: 50,
                w: 200,
                h: 150,
            },
            lasso: None,
        };
        let up_left = feed(
            &mut rectangle(),
            &layout,
            [
                Input::Down((300, 200)),
                Input::Move((100, 50)),
                Input::Up((100, 50)),
            ],
        );
        let down_right = feed(
            &mut rectangle(),
            &layout,
            [
                Input::Down((100, 50)),
                Input::Move((300, 200)),
                Input::Up((300, 200)),
            ],
        );
        assert_eq!(up_left, vec![Effect::Dragging(true), expected.clone()]);
        assert_eq!(down_right, vec![Effect::Dragging(true), expected]);
    }

    #[test]
    fn a_drag_that_collapses_stops_without_a_shot() {
        let layout = desk();
        let mut machine = rectangle();
        assert_eq!(
            feed(
                &mut machine,
                &layout,
                [Input::Down((100, 100)), Input::Move((150, 150))]
            ),
            vec![Effect::Dragging(true)]
        );
        assert!(feed(&mut machine, &layout, [Input::Move((100, 100))]).is_empty());
        assert_eq!(
            feed(&mut machine, &layout, [Input::Up((100, 100))]),
            vec![Effect::Dragging(false)]
        );
    }

    #[test]
    fn right_click_and_escape_cancel_once() {
        let layout = desk();
        let mut by_click = rectangle();
        assert_eq!(
            feed(&mut by_click, &layout, [Input::RightUp]),
            vec![Effect::Cancelled { focus_lost: false }]
        );
        assert!(
            feed(
                &mut by_click,
                &layout,
                [Input::RightUp, Input::Key(Key::Escape)]
            )
            .is_empty()
        );
        let mut by_key = rectangle();
        assert_eq!(
            feed(&mut by_key, &layout, [Input::Key(Key::Escape)]),
            vec![Effect::Cancelled { focus_lost: false }]
        );
        assert!(feed(&mut by_key, &layout, [Input::Key(Key::Escape)]).is_empty());
    }

    #[test]
    fn keys_switch_modes_and_four_is_full_screen() {
        let layout = desk();
        let mut machine = rectangle();
        assert_eq!(
            feed(
                &mut machine,
                &layout,
                [Input::Key(Key::Mode(SnipMode::Freeform))]
            ),
            vec![Effect::Mode(SnipMode::Freeform)]
        );
        assert_eq!(
            feed(
                &mut machine,
                &layout,
                [Input::Key(Key::Mode(SnipMode::Window))]
            ),
            vec![Effect::Mode(SnipMode::Window)]
        );
        assert_eq!(
            feed(
                &mut machine,
                &layout,
                [Input::Key(Key::Mode(SnipMode::Rectangle))]
            ),
            vec![Effect::Mode(SnipMode::Rectangle)]
        );
        assert_eq!(
            feed(&mut machine, &layout, [Input::Key(Key::FullScreen)]),
            vec![Effect::FullScreen]
        );
        assert!(!machine.closed);
    }

    #[test]
    fn a_click_on_a_window_captures_it_and_outside_any_window_the_monitor() {
        let layout = desk();
        let mut machine = Machine::new(SnipMode::Window, (60, 60));
        assert_eq!(
            feed(
                &mut machine,
                &layout,
                [Input::Down((60, 60)), Input::Up((60, 60))]
            ),
            vec![Effect::Done {
                area: Rect {
                    x: 50,
                    y: 50,
                    w: 100,
                    h: 100,
                },
                lasso: None,
            }]
        );
        let mut outside = Machine::new(SnipMode::Window, (-1000, 500));
        assert_eq!(
            feed(
                &mut outside,
                &layout,
                [Input::Down((-1000, 500)), Input::Up((-1000, 500))]
            ),
            vec![Effect::Done {
                area: Rect {
                    x: -1920,
                    y: 0,
                    w: 1920,
                    h: 1080,
                },
                lasso: None,
            }]
        );
    }

    #[test]
    fn nothing_follows_a_finished_tool() {
        let layout = desk();
        let mut machine = rectangle();
        let part = Rect {
            x: 10,
            y: 10,
            w: 20,
            h: 20,
        };
        assert_eq!(
            feed(&mut machine, &layout, [Input::Finish(part)]),
            vec![Effect::Done {
                area: part,
                lasso: None,
            }]
        );
        assert!(
            feed(
                &mut machine,
                &layout,
                [
                    Input::Down((1, 1)),
                    Input::Move((50, 50)),
                    Input::Up((50, 50)),
                    Input::Key(Key::Escape),
                    Input::RightUp,
                    Input::Close,
                    Input::Finish(part),
                    Input::Activated(false),
                ],
            )
            .is_empty()
        );
    }

    #[test]
    fn losing_the_capture_ends_the_drag_without_a_shot() {
        let layout = desk();
        let mut machine = rectangle();
        assert_eq!(
            feed(
                &mut machine,
                &layout,
                [Input::Down((100, 100)), Input::Move((110, 100))]
            ),
            vec![Effect::Dragging(true)]
        );
        assert_eq!(
            feed(&mut machine, &layout, [Input::Lost]),
            vec![Effect::Dragging(false)]
        );
        assert!(feed(&mut machine, &layout, [Input::Up((110, 100))]).is_empty());
    }

    #[test]
    fn deactivation_cancels_only_after_the_window_was_active() {
        let layout = desk();
        let mut machine = rectangle();
        assert!(feed(&mut machine, &layout, [Input::Activated(false)]).is_empty());
        assert!(feed(&mut machine, &layout, [Input::Activated(true)]).is_empty());
        assert_eq!(
            feed(&mut machine, &layout, [Input::Activated(false)]),
            vec![Effect::Cancelled { focus_lost: true }]
        );
    }

    #[test]
    fn a_cancel_by_the_keyboard_or_the_mouse_keeps_the_focus_to_give_back() {
        let layout = desk();
        let mut by_key = rectangle();
        assert_eq!(
            feed(
                &mut by_key,
                &layout,
                [Input::Activated(true), Input::Key(Key::Escape)]
            ),
            vec![Effect::Cancelled { focus_lost: false }]
        );
        let mut by_click = rectangle();
        assert_eq!(
            feed(
                &mut by_click,
                &layout,
                [Input::Activated(true), Input::RightUp]
            ),
            vec![Effect::Cancelled { focus_lost: false }]
        );
    }

    #[test]
    fn a_freeform_drag_samples_two_pixels_apart_and_closes_on_release() {
        let layout = desk();
        let mut machine = Machine::new(SnipMode::Freeform, (0, 0));
        assert!(
            feed(
                &mut machine,
                &layout,
                [Input::Down((0, 0)), Input::Move((1, 1))]
            )
            .is_empty()
        );
        assert_eq!(
            feed(&mut machine, &layout, [Input::Move((5, 5))]),
            vec![Effect::Dragging(true)]
        );
        assert!(
            feed(
                &mut machine,
                &layout,
                [Input::Move((6, 6)), Input::Move((8, 5))]
            )
            .is_empty()
        );
        assert_eq!(
            feed(&mut machine, &layout, [Input::Up((8, 5))]),
            vec![Effect::Done {
                area: Rect {
                    x: 0,
                    y: 0,
                    w: 9,
                    h: 6,
                },
                lasso: Some(vec![(0, 0), (5, 5), (8, 5)]),
            }]
        );
    }

    #[test]
    fn a_mode_change_during_a_drag_stops_it_and_says_so() {
        let layout = desk();
        let mut machine = rectangle();
        assert_eq!(
            feed(
                &mut machine,
                &layout,
                [Input::Down((100, 100)), Input::Move((120, 120))]
            ),
            vec![Effect::Dragging(true)]
        );
        assert_eq!(
            feed(
                &mut machine,
                &layout,
                [Input::Key(Key::Mode(SnipMode::Freeform))]
            ),
            vec![Effect::Dragging(false), Effect::Mode(SnipMode::Freeform)]
        );
    }

    #[test]
    fn set_mode_does_not_report_a_mode() {
        let layout = desk();
        let mut machine = rectangle();
        assert!(feed(&mut machine, &layout, [Input::SetMode(SnipMode::Window)]).is_empty());
        assert_eq!(machine.mode, SnipMode::Window);
    }

    #[test]
    fn dim_halves_every_channel() {
        let mut out = [0u32; 2];
        dim(&[0x00ff_8001, 0x0010_2030], &mut out);
        assert_eq!(out, [0x007f_4000, 0x0008_1018]);
    }

    #[test]
    fn bands_cover_the_outer_rect_without_the_hole() {
        let outer = Rect {
            x: 0,
            y: 0,
            w: 10,
            h: 10,
        };
        let hole = Rect {
            x: 3,
            y: 4,
            w: 4,
            h: 2,
        };
        let parts = bands(outer, hole);
        for y in outer.y..outer.y + outer.h {
            for x in outer.x..outer.x + outer.w {
                let covered = parts.iter().filter(|part| part.contains((x, y))).count();
                assert_eq!(covered, usize::from(!hole.contains((x, y))));
            }
        }
        assert_eq!(bands(outer, Rect::default()), vec![outer]);
    }

    #[test]
    fn a_region_gives_its_rectangles_moved_by_the_origin() {
        use windows_sys::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, RGN_OR};
        let region = owned(unsafe { CreateRectRgn(0, 0, 10, 10) }).unwrap();
        let other = owned(unsafe { CreateRectRgn(20, 20, 30, 25) }).unwrap();
        unsafe { CombineRgn(region.0, region.0, other.0, RGN_OR) };
        let mut areas = region_areas(region.0, (-5, -5));
        areas.sort_by_key(|area| (area.x, area.y));
        assert_eq!(
            areas,
            vec![
                Rect {
                    x: -5,
                    y: -5,
                    w: 10,
                    h: 10,
                },
                Rect {
                    x: 15,
                    y: 15,
                    w: 10,
                    h: 5,
                },
            ]
        );
    }

    fn selection_look(area: Rect, label: Option<Rect>) -> Look {
        Look {
            shape: Shape::Area(area),
            label,
            outline: 2,
        }
    }

    #[test]
    fn damage_leaves_the_clear_interior_of_a_moved_selection_alone() {
        let before = selection_look(
            Rect {
                x: 0,
                y: 0,
                w: 100,
                h: 100,
            },
            None,
        );
        let after = selection_look(
            Rect {
                x: 1,
                y: 0,
                w: 100,
                h: 100,
            },
            None,
        );
        let areas = damage(&before, &after);
        let hit = |point: (i32, i32)| areas.iter().any(|area| area.contains(point));
        assert!(!hit((50, 50)));
        assert!(hit((0, 50)));
        assert!(hit((100, 50)));
        assert!(!hit((500, 500)));
    }

    #[test]
    fn damage_repaints_a_label_inside_the_selection() {
        let label = Rect {
            x: 40,
            y: 40,
            w: 20,
            h: 10,
        };
        let area = Rect {
            x: 0,
            y: 0,
            w: 100,
            h: 100,
        };
        let before = selection_look(area, Some(label));
        let after = selection_look(area, None);
        let areas = damage(&before, &after);
        assert!(areas.iter().any(|part| part.contains((45, 45))));
    }

    fn fixture() -> Rect {
        Rect {
            x: -100,
            y: -50,
            w: 200,
            h: 120,
        }
    }

    fn light_value(frame: Rect, point: (i32, i32)) -> u32 {
        let (x, y) = (point.0 - frame.x, point.1 - frame.y);
        ((((x * 7 + 3) & 0xff) as u32) << 16)
            | ((((y * 5 + 1) & 0xff) as u32) << 8)
            | ((x ^ y) & 0xff) as u32
    }

    fn pattern(frame: Rect) -> Vec<u8> {
        (0..frame.h)
            .flat_map(|y| {
                (0..frame.w)
                    .flat_map(move |x| light_value(frame, (frame.x + x, frame.y + y)).to_le_bytes())
            })
            .collect()
    }

    fn scene(frame: Rect, windows: Vec<Rect>) -> Offscreen {
        let screen =
            FrozenScreen::from_bgrx(&pattern(frame), frame, windows, vec![(frame, 96)]).unwrap();
        Offscreen::new(screen, COLORS).unwrap()
    }

    fn canvas_pixel(offscreen: &Offscreen, frame: Rect, point: (i32, i32)) -> u32 {
        let index = (point.1 - frame.y) * frame.w + (point.0 - frame.x);
        offscreen.canvas.pixels()[index as usize] & 0x00ff_ffff
    }

    fn dimmed(value: u32) -> u32 {
        (value >> 1) & 0x007f_7f7f
    }

    #[test]
    fn the_selection_is_clear_and_the_rest_dimmed() {
        let frame = fixture();
        let mut scene = scene(frame, Vec::new());
        scene.select((-40, 0), (30, 40));
        scene.redraw(&[frame]);
        assert_eq!(
            canvas_pixel(&scene, frame, (-20, 20)),
            light_value(frame, (-20, 20)) & 0x00ff_ffff
        );
        assert_eq!(
            canvas_pixel(&scene, frame, (60, 40)),
            dimmed(light_value(frame, (60, 40)))
        );
    }

    #[test]
    fn a_partial_repaint_matches_a_full_one() {
        let frame = fixture();
        let mut partial = scene(frame, Vec::new());
        partial.select((-90, -40), (-10, 10));
        partial.redraw(&[frame]);
        let dirty = partial.select((-30, 5), (80, 60));
        assert_ne!(dirty, vec![frame]);
        partial.redraw(&dirty);
        for end in [(-60, 30), (40, -20), (-20, 50)] {
            let dirty = partial.select((-30, 5), end);
            partial.redraw(&dirty);
        }
        let mut full = scene(frame, Vec::new());
        full.select((-30, 5), (-20, 50));
        full.redraw(&[frame]);
        assert!(
            partial
                .canvas
                .pixels()
                .iter()
                .zip(full.canvas.pixels())
                .all(|(a, b)| a & 0x00ff_ffff == b & 0x00ff_ffff)
        );
    }

    #[test]
    fn the_lasso_shows_its_inside_clear() {
        let frame = fixture();
        let mut scene = scene(frame, Vec::new());
        scene.state.machine.mode = SnipMode::Freeform;
        let mut edge: Vec<(i32, i32)> = Vec::new();
        edge.extend((0..=10).map(|i| (-90 + 8 * i, -40)));
        edge.extend((1..=10).map(|i| (-10 - 8 * i, -40 + 6 * i)));
        edge.extend((1..=10).map(|i| (-90, 20 - 6 * i)));
        scene.state.apply(Input::Down((-90, -40)));
        for point in edge {
            scene.state.apply(Input::Move(point));
        }
        scene.redraw(&[frame]);
        assert_eq!(
            canvas_pixel(&scene, frame, (-85, -30)),
            light_value(frame, (-85, -30)) & 0x00ff_ffff
        );
        assert_eq!(
            canvas_pixel(&scene, frame, (-15, 10)),
            dimmed(light_value(frame, (-15, 10)))
        );
    }

    #[test]
    fn the_hovered_window_is_clear() {
        let frame = fixture();
        let window = Rect {
            x: -50,
            y: -20,
            w: 100,
            h: 60,
        };
        let mut scene = scene(frame, vec![window]);
        scene.state.machine.mode = SnipMode::Window;
        scene.state.machine.cursor = (0, 0);
        scene.redraw(&[frame]);
        assert_eq!(
            canvas_pixel(&scene, frame, (0, 0)),
            light_value(frame, (0, 0)) & 0x00ff_ffff
        );
        assert_eq!(
            canvas_pixel(&scene, frame, (60, 40)),
            dimmed(light_value(frame, (60, 40)))
        );
    }

    #[test]
    fn cut_reads_the_frozen_pixels() {
        let frame = Rect {
            x: -1920,
            y: 0,
            w: 24,
            h: 16,
        };
        let screen =
            FrozenScreen::from_bgrx(&pattern(frame), frame, Vec::new(), vec![(frame, 96)]).unwrap();
        let part = Rect {
            x: -1910,
            y: 2,
            w: 6,
            h: 4,
        };
        let mut pixels = Vec::new();
        for y in part.y..part.y + part.h {
            for x in part.x..part.x + part.w {
                let value = light_value(frame, (x, y));
                pixels.extend_from_slice(&[
                    (value >> 16) as u8,
                    (value >> 8) as u8,
                    value as u8,
                    255,
                ]);
            }
        }
        assert_eq!(
            screen.cut(&part),
            Some(Picture {
                width: 6,
                height: 4,
                pixels,
            })
        );
    }

    #[test]
    fn freeform_shots_are_transparent_outside() {
        let frame = Rect {
            x: 0,
            y: 0,
            w: 40,
            h: 40,
        };
        let screen =
            FrozenScreen::from_bgrx(&pattern(frame), frame, Vec::new(), vec![(frame, 96)]).unwrap();
        let points = [(2, 2), (30, 2), (2, 30)];
        let area = bounds(&points);
        let shot = shot(&screen, area, Some(&points[..])).unwrap();
        assert!(shot.freeform);
        assert_eq!(shot.frame, area);
        let alpha =
            |x: u32, y: u32| shot.picture.pixels[((y * shot.picture.width + x) * 4 + 3) as usize];
        assert_eq!(alpha(3, 3), 255);
        assert_eq!(alpha(23, 23), 0);
    }
}
