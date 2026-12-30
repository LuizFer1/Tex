use std::rc::Rc;

use crate::ink::{Pen, Point, Sketch, Stroke};
use crate::{Picture, Rect};

/// How the crop is shown: `scale` view pixels per image pixel, and `(x, y)` the top-left of the view
/// in view pixels from the crop's corner (negative when the crop is centred in a bigger view).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub scale: f32,
    pub x: f32,
    pub y: f32,
    pub width: u32,
    pub height: u32,
}

/// Draws sketches for the editor. It keeps the scaled base and the finished strokes between calls,
/// so a live stroke only blends over them.
pub struct Canvas {
    key: Option<Key>,
    clip: Rect,
    base: Picture,
    finished: Picture,
    drawn: Vec<Rc<Stroke>>,
    output: Picture,
    live_area: Option<Rect>,
    scratch: Scratch,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Key {
    sketch: u64,
    crop: Rect,
    view: View,
}

impl Canvas {
    pub fn new() -> Canvas {
        Canvas {
            key: None,
            clip: Rect::default(),
            base: blank_picture(),
            finished: blank_picture(),
            drawn: Vec::new(),
            output: blank_picture(),
            live_area: None,
            scratch: Scratch::default(),
        }
    }

    /// The picture as seen in `view`, pixels outside the crop transparent. The result stays valid
    /// until the next call.
    pub fn draw(&mut self, sketch: &Sketch, view: &View, live: Option<&Stroke>) -> &Picture {
        let crop = sketch.current().crop;
        let key = Key {
            sketch: sketch.id,
            crop,
            view: *view,
        };
        if self.key != Some(key) {
            let (base, clip) = scale_crop(&sketch.base, crop, view);
            self.finished = base.clone();
            self.output = base.clone();
            self.base = base;
            self.clip = clip;
            self.drawn.clear();
            self.live_area = None;
            self.key = Some(key);
        }

        let strokes = &sketch.current().strokes;
        let shared = self.drawn.len() <= strokes.len()
            && self
                .drawn
                .iter()
                .zip(strokes)
                .all(|(kept, stroke)| Rc::ptr_eq(kept, stroke));
        if !shared {
            self.finished.pixels.copy_from_slice(&self.base.pixels);
            self.output.pixels.copy_from_slice(&self.base.pixels);
            self.drawn.clear();
            self.live_area = None;
        }
        if let Some(area) = self.live_area.take() {
            copy_area(&self.finished, &mut self.output, area);
        }

        let map = Map {
            origin: (crop.x as f32, crop.y as f32),
            scale: view.scale,
            shift: (view.x, view.y),
        };
        let known = self.drawn.len();
        let mut changed: Option<Rect> = None;
        for stroke in &strokes[known..] {
            if let Some(area) = composite(
                &mut self.finished,
                stroke,
                map,
                self.clip,
                &mut self.scratch,
            ) {
                changed = Some(changed.map_or(area, |so_far| so_far.union(&area)));
            }
            self.drawn.push(Rc::clone(stroke));
        }
        if let Some(area) = changed {
            copy_area(&self.finished, &mut self.output, area);
        }

        self.live_area = match live {
            Some(stroke) => composite(&mut self.output, stroke, map, self.clip, &mut self.scratch),
            None => None,
        };
        &self.output
    }
}

impl Default for Canvas {
    fn default() -> Canvas {
        Canvas::new()
    }
}

impl Sketch {
    /// The cropped picture at full resolution, with every stroke.
    pub fn render(&self) -> Picture {
        let crop = self.current().crop;
        let mut picture = crop_picture(&self.base, crop);
        let map = Map {
            origin: (crop.x as f32, crop.y as f32),
            scale: 1.0,
            shift: (0.0, 0.0),
        };
        let clip = Rect {
            x: 0,
            y: 0,
            w: crop.w,
            h: crop.h,
        };
        let mut scratch = Scratch::default();
        for stroke in &self.current().strokes {
            composite(&mut picture, stroke, map, clip, &mut scratch);
        }
        picture
    }
}

/// Maps between the original picture and a target (the render or a view). `scale` is target pixels
/// per image pixel, `origin` the crop's corner and `shift` the target's top-left in target pixels.
#[derive(Clone, Copy)]
struct Map {
    origin: (f32, f32),
    scale: f32,
    shift: (f32, f32),
}

impl Map {
    fn to_target(self, point: Point) -> (f32, f32) {
        (
            (point.x - self.origin.0) * self.scale - self.shift.0,
            (point.y - self.origin.1) * self.scale - self.shift.1,
        )
    }
}

#[derive(Default)]
struct Scratch {
    cover: Vec<f32>,
}

fn blank_picture() -> Picture {
    Picture {
        width: 0,
        height: 0,
        pixels: Vec::new(),
    }
}

/// Blends `stroke` into `target` inside `clip` and returns the area it may have changed. Each pixel
/// takes the largest coverage of the stroke's segments, so a stroke that goes back over itself
/// changes nothing more.
fn composite(
    target: &mut Picture,
    stroke: &Stroke,
    map: Map,
    clip: Rect,
    scratch: &mut Scratch,
) -> Option<Rect> {
    let mut corners = stroke.points.iter().map(|point| map.to_target(*point));
    let first = corners.next()?;
    let (lo, hi) = corners.fold((first, first), |(lo, hi), (x, y)| {
        ((lo.0.min(x), lo.1.min(y)), (hi.0.max(x), hi.1.max(y)))
    });
    let radius = stroke.width * map.scale / 2.0;
    let area = pixel_box(lo, hi, radius + 1.0).intersect(&clip)?;

    let cover = &mut scratch.cover;
    cover.clear();
    cover.resize((area.w as usize) * (area.h as usize), 0.0);
    match stroke.points.as_slice() {
        [only] => cover_segment(cover, area, map, radius, *only, *only),
        points => {
            for pair in points.windows(2) {
                cover_segment(cover, area, map, radius, pair[0], pair[1]);
            }
        }
    }

    let highlighter = stroke.pen == Pen::Highlighter;
    let width = target.width as usize;
    let span = area.w as usize;
    for (row, cells) in cover.chunks_exact(span).enumerate() {
        let line = (area.y as usize + row) * width + area.x as usize;
        for (column, &value) in cells.iter().enumerate() {
            if value > 0.0 {
                let at = (line + column) * 4;
                over(
                    &mut target.pixels[at..at + 4],
                    stroke.color,
                    value,
                    highlighter,
                );
            }
        }
    }
    Some(area)
}

/// Raises the coverage of the pixels of `area` near the segment `from`–`to`, scanning only the
/// segment's own box. The pixel centre is taken in the original picture, so a render and a view at
/// scale 1 compute the same numbers; the distance is scaled to target pixels.
fn cover_segment(cover: &mut [f32], area: Rect, map: Map, radius: f32, from: Point, to: Point) {
    let (a, b) = (map.to_target(from), map.to_target(to));
    let lo = (a.0.min(b.0), a.1.min(b.1));
    let hi = (a.0.max(b.0), a.1.max(b.1));
    let Some(bounds) = pixel_box(lo, hi, radius + 1.0).intersect(&area) else {
        return;
    };
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let length = dx * dx + dy * dy;
    let along = if length > 0.0 { 1.0 / length } else { 0.0 };
    let edge = radius + 0.5;
    let reach = (edge / map.scale) * (edge / map.scale);
    let inverse_scale = 1.0 / map.scale;
    let span = area.w as usize;
    for y in bounds.y..bounds.y + bounds.h {
        let sy = (y as f32 + 0.5 + map.shift.1) * inverse_scale + map.origin.1;
        let row = (y - area.y) as usize * span;
        for x in bounds.x..bounds.x + bounds.w {
            let sx = (x as f32 + 0.5 + map.shift.0) * inverse_scale + map.origin.0;
            let t = (((sx - from.x) * dx + (sy - from.y) * dy) * along).clamp(0.0, 1.0);
            let (qx, qy) = (sx - (from.x + t * dx), sy - (from.y + t * dy));
            let squared = qx * qx + qy * qy;
            if squared < reach {
                let at = row + (x - area.x) as usize;
                let value = (edge - squared.sqrt() * map.scale).clamp(0.0, 1.0);
                cover[at] = cover[at].max(value);
            }
        }
    }
}

/// The whole pixels a stroke between `lo` and `hi` (target coordinates) can reach.
fn pixel_box(lo: (f32, f32), hi: (f32, f32), reach: f32) -> Rect {
    let x = (lo.0 - reach).floor() as i32;
    let y = (lo.1 - reach).floor() as i32;
    Rect {
        x,
        y,
        w: ((hi.0 + reach).ceil() as i32).saturating_sub(x),
        h: ((hi.1 + reach).ceil() as i32).saturating_sub(y),
    }
}

const INV_255: f32 = 1.0 / 255.0;

/// Lays `color` over a pixel with `cover` as its alpha (straight alpha). The highlighter multiplies
/// `color` with the pixel, a transparent part of the pixel counting as white.
fn over(pixel: &mut [u8], color: [u8; 3], cover: f32, highlighter: bool) {
    let below = f32::from(pixel[3]) * INV_255;
    let keep = below * (1.0 - cover);
    let alpha = cover + keep;
    let inverse = 1.0 / alpha;
    for (channel, &paint) in pixel[..3].iter_mut().zip(&color) {
        let old = f32::from(*channel);
        let paint = f32::from(paint);
        let source = if highlighter {
            (old * below + 255.0 * (1.0 - below)) * paint * INV_255
        } else {
            paint
        };
        *channel = ((source * cover + old * keep) * inverse + 0.5) as u8;
    }
    pixel[3] = (alpha * 255.0).round() as u8;
}

/// The crop of `source` at full resolution. Transparent pixels come out with black color, as the
/// view does.
fn crop_picture(source: &Picture, crop: Rect) -> Picture {
    let stride = source.width as usize * 4;
    let row = crop.w as usize * 4;
    let mut pixels = Vec::with_capacity(row * crop.h as usize);
    for y in crop.y..crop.y + crop.h {
        let start = y as usize * stride + crop.x as usize * 4;
        pixels.extend_from_slice(&source.pixels[start..start + row]);
    }
    for pixel in pixels.as_chunks_mut::<4>().0 {
        if pixel[3] == 0 {
            pixel[..3].fill(0);
        }
    }
    Picture {
        width: crop.w as u32,
        height: crop.h as u32,
        pixels,
    }
}

/// The crop of `source` drawn at `view`, and the part of the view the crop covers. Downscaling
/// averages the alpha-weighted pixels under each view pixel; from 1.0 up each view pixel takes the
/// nearest one.
fn scale_crop(source: &Picture, crop: Rect, view: &View) -> (Picture, Rect) {
    let (width, height) = (view.width as usize, view.height as usize);
    let mut pixels = vec![0; width * height * 4];
    let mut clip = Rect::default();
    if !crop.is_empty() && view.scale > 0.0 {
        let columns = axis(view.width, view.x, view.scale, crop.w as u32);
        let rows = axis(view.height, view.y, view.scale, crop.h as u32);
        let (x0, x1) = covered(&columns);
        let (y0, y1) = covered(&rows);
        clip = Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        };
        let stride = source.width as usize * 4;
        for (row, &(row_from, row_to)) in rows.spans.iter().enumerate() {
            for (column, &(column_from, column_to)) in columns.spans.iter().enumerate() {
                let mut sum = [0.0f32; 4];
                for &(source_row, row_weight) in &rows.taps[row_from..row_to] {
                    let line = (crop.y as usize + source_row) * stride;
                    for &(source_column, column_weight) in &columns.taps[column_from..column_to] {
                        let at = line + (crop.x as usize + source_column) * 4;
                        let pixel = &source.pixels[at..at + 4];
                        let weight = row_weight * column_weight * f32::from(pixel[3]);
                        sum[0] += weight * f32::from(pixel[0]);
                        sum[1] += weight * f32::from(pixel[1]);
                        sum[2] += weight * f32::from(pixel[2]);
                        sum[3] += weight;
                    }
                }
                let alpha = sum[3].round();
                if alpha >= 1.0 {
                    let at = (row * width + column) * 4;
                    for (channel, total) in pixels[at..at + 3].iter_mut().zip(&sum[..3]) {
                        *channel = (total / sum[3]).round() as u8;
                    }
                    pixels[at + 3] = alpha as u8;
                }
            }
        }
    }
    (
        Picture {
            width: view.width,
            height: view.height,
            pixels,
        },
        clip,
    )
}

/// For one axis of the view: the source pixels each view pixel reads, with their shares.
struct Axis {
    spans: Vec<(usize, usize)>,
    taps: Vec<(usize, f32)>,
}

/// `offset` is where the view starts in view pixels from the crop's corner.
fn axis(length: u32, offset: f32, scale: f32, source: u32) -> Axis {
    let source = source as f32;
    let mut axis = Axis {
        spans: Vec::with_capacity(length as usize),
        taps: Vec::new(),
    };
    for index in 0..length {
        let start = axis.taps.len();
        let first = index as f32 + offset;
        if scale >= 1.0 {
            let pixel = ((first + 0.5) / scale).floor();
            if (0.0..source).contains(&pixel) {
                axis.taps.push((pixel as usize, 1.0));
            }
        } else {
            let (from, to) = (first / scale, (first + 1.0) / scale);
            let pixels = from.floor().max(0.0) as usize..to.ceil().min(source) as usize;
            for pixel in pixels {
                let overlap = to.min(pixel as f32 + 1.0) - from.max(pixel as f32);
                if overlap > 0.0 {
                    axis.taps.push((pixel, overlap * scale));
                }
            }
        }
        axis.spans.push((start, axis.taps.len()));
    }
    axis
}

/// The first view pixel and the end of the view pixels the axis reads (`(0, 0)` when none).
fn covered(axis: &Axis) -> (i32, i32) {
    let first = axis.spans.iter().position(|span| span.0 < span.1);
    let last = axis.spans.iter().rposition(|span| span.0 < span.1);
    match (first, last) {
        (Some(first), Some(last)) => (first as i32, last as i32 + 1),
        _ => (0, 0),
    }
}

fn copy_area(from: &Picture, to: &mut Picture, area: Rect) {
    let stride = to.width as usize * 4;
    let (left, width) = (area.x as usize * 4, area.w as usize * 4);
    for row in area.y..area.y + area.h {
        let start = row as usize * stride + left;
        to.pixels[start..start + width].copy_from_slice(&from.pixels[start..start + width]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank(width: u32, height: u32) -> Picture {
        Picture {
            width,
            height,
            pixels: vec![0; (width * height * 4) as usize],
        }
    }

    fn white(width: u32, height: u32) -> Picture {
        Picture {
            width,
            height,
            pixels: [255, 255, 255, 255].repeat((width * height) as usize),
        }
    }

    fn gray(width: u32, height: u32) -> Picture {
        Picture {
            width,
            height,
            pixels: [200, 200, 200, 255].repeat((width * height) as usize),
        }
    }

    fn patterned(width: u32, height: u32) -> Picture {
        let pixels = (0..height)
            .flat_map(|y| {
                (0..width).flat_map(move |x| {
                    [
                        ((x * 37 + y * 11) % 256) as u8,
                        ((x * 5 + y * 73) % 256) as u8,
                        ((x * x + y * 3) % 256) as u8,
                        ((x * 7 + y * 13) % 4 * 85) as u8,
                    ]
                })
            })
            .collect();
        Picture {
            width,
            height,
            pixels,
        }
    }

    fn stroke(pen: Pen, color: [u8; 3], width: f32, points: &[(f32, f32)]) -> Stroke {
        Stroke {
            pen,
            color,
            width,
            points: points.iter().map(|&(x, y)| Point { x, y }).collect(),
        }
    }

    fn pixel(picture: &Picture, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * picture.width + x) * 4) as usize;
        picture.pixels[at..at + 4].try_into().unwrap()
    }

    fn shown(scale: f32, x: f32, y: f32, width: u32, height: u32) -> View {
        View {
            scale,
            x,
            y,
            width,
            height,
        }
    }

    fn check(canvas: &mut Canvas, sketch: &Sketch, view: &View, live: Option<&Stroke>) {
        let cached = canvas.draw(sketch, view, live).clone();
        let fresh = Canvas::new().draw(sketch, view, live).clone();
        assert_eq!(cached, fresh);
    }

    #[test]
    fn a_pen_stroke_paints_its_color_at_the_center() {
        let mut sketch = Sketch::new(blank(20, 20));
        sketch.add(stroke(
            Pen::Pen,
            [10, 200, 30],
            3.0,
            &[(4.0, 10.0), (16.0, 10.0)],
        ));
        let picture = sketch.render();
        assert_eq!(pixel(&picture, 10, 10), [10, 200, 30, 255]);
        assert_eq!(pixel(&picture, 10, 8), [10, 200, 30, 128]);
        assert_eq!(pixel(&picture, 10, 2), [0, 0, 0, 0]);
    }

    #[test]
    fn a_single_point_paints_a_dot() {
        let mut sketch = Sketch::new(blank(20, 20));
        sketch.add(stroke(Pen::Pen, [9, 9, 9], 4.0, &[(10.0, 10.0)]));
        let picture = sketch.render();
        assert_eq!(pixel(&picture, 10, 10), [9, 9, 9, 255]);
        assert_eq!(pixel(&picture, 15, 10), [0, 0, 0, 0]);
    }

    #[test]
    fn the_highlighter_multiplies_over_the_picture() {
        let mut sketch = Sketch::new(gray(30, 20));
        sketch.add(stroke(
            Pen::Highlighter,
            [255, 128, 0],
            6.0,
            &[(4.0, 10.0), (24.0, 10.0)],
        ));
        let picture = sketch.render();
        assert_eq!(pixel(&picture, 10, 10), [200, 100, 0, 255]);
    }

    #[test]
    fn the_highlighter_does_not_darken_over_itself() {
        let mut back_and_forth = Sketch::new(gray(30, 20));
        back_and_forth.add(stroke(
            Pen::Highlighter,
            [255, 128, 0],
            6.0,
            &[(4.0, 10.0), (24.0, 10.0), (4.0, 10.0)],
        ));
        let mut single = Sketch::new(gray(30, 20));
        single.add(stroke(
            Pen::Highlighter,
            [255, 128, 0],
            6.0,
            &[(4.0, 10.0), (24.0, 10.0)],
        ));
        assert_eq!(back_and_forth.render(), single.render());
    }

    #[test]
    fn the_highlighter_over_transparency_paints_its_color() {
        let mut sketch = Sketch::new(blank(20, 20));
        sketch.add(stroke(
            Pen::Highlighter,
            [255, 227, 77],
            3.0,
            &[(4.0, 10.0), (16.0, 10.0)],
        ));
        let picture = sketch.render();
        assert_eq!(pixel(&picture, 10, 10), [255, 227, 77, 255]);
        assert_eq!(pixel(&picture, 10, 8), [255, 227, 77, 128]);
    }

    #[test]
    fn strokes_stay_in_place_after_a_crop_and_undo() {
        let mut sketch = Sketch::new(white(100, 100));
        sketch.add(stroke(
            Pen::Pen,
            [255, 0, 0],
            6.0,
            &[(50.0, 50.0), (60.0, 50.0)],
        ));
        let full = sketch.render();
        assert!(sketch.crop(Rect {
            x: 40,
            y: 40,
            w: 40,
            h: 40,
        }));
        let cropped = sketch.render();
        assert_eq!((cropped.width, cropped.height), (40, 40));
        assert_eq!(pixel(&cropped, 10, 10), pixel(&full, 50, 50));
        assert_eq!(pixel(&cropped, 10, 10), [255, 0, 0, 255]);
        assert!(sketch.undo());
        assert_eq!(sketch.render(), full);
    }

    #[test]
    fn the_view_matches_the_render_at_full_size() {
        let mut sketch = Sketch::new(patterned(40, 30));
        sketch.add(stroke(
            Pen::Pen,
            [255, 0, 0],
            3.5,
            &[(4.25, 5.1), (30.7, 25.3)],
        ));
        sketch.add(stroke(
            Pen::Highlighter,
            [255, 255, 0],
            8.0,
            &[(2.6, 20.2), (36.4, 6.9)],
        ));
        assert!(sketch.crop(Rect {
            x: 3,
            y: 2,
            w: 30,
            h: 20,
        }));
        let rendered = sketch.render();
        let fitted = Canvas::new()
            .draw(&sketch, &shown(1.0, 0.0, 0.0, 30, 20), None)
            .clone();
        assert_eq!(fitted, rendered);

        let padded = Canvas::new()
            .draw(&sketch, &shown(1.0, -5.0, -3.0, 38, 26), None)
            .clone();
        let mut expected = blank(38, 26);
        for y in 0..20 {
            for x in 0..30 {
                let at = (((y + 3) * 38 + x + 5) * 4) as usize;
                expected.pixels[at..at + 4].copy_from_slice(&pixel(&rendered, x, y));
            }
        }
        assert_eq!(padded, expected);
    }

    #[test]
    fn outside_the_picture_is_transparent() {
        let mut sketch = Sketch::new(white(10, 10));
        assert!(sketch.crop(Rect {
            x: 2,
            y: 2,
            w: 4,
            h: 4,
        }));
        sketch.add(stroke(
            Pen::Pen,
            [0, 0, 255],
            2.0,
            &[(0.0, 4.0), (10.0, 4.0)],
        ));
        let picture = Canvas::new()
            .draw(&sketch, &shown(1.0, -2.0, -2.0, 8, 8), None)
            .clone();
        assert_eq!(pixel(&picture, 0, 0), [0, 0, 0, 0]);
        assert_eq!(pixel(&picture, 7, 7), [0, 0, 0, 0]);
        assert_eq!(pixel(&picture, 1, 5), [0, 0, 0, 0]);
        assert_eq!(pixel(&picture, 3, 4), [0, 0, 255, 255]);
    }

    #[test]
    fn a_downscaled_view_weights_color_by_alpha() {
        let base = Picture {
            width: 2,
            height: 2,
            pixels: vec![255, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 255, 0, 0, 0, 0],
        };
        let sketch = Sketch::new(base);
        let picture = Canvas::new()
            .draw(&sketch, &shown(0.5, 0.0, 0.0, 1, 1), None)
            .clone();
        assert_eq!(pixel(&picture, 0, 0), [255, 0, 0, 128]);
    }

    #[test]
    fn the_canvas_follows_undo_and_live_strokes() {
        let mut sketch = Sketch::new(patterned(60, 40));
        let mut canvas = Canvas::new();
        let small = shown(0.75, 3.0, -2.0, 50, 40);
        let large = shown(1.5, -4.0, 1.0, 70, 50);
        let pen_live = stroke(Pen::Pen, [255, 0, 0], 3.0, &[(5.0, 5.0), (20.0, 9.0)]);
        let growing = stroke(
            Pen::Highlighter,
            [255, 230, 80],
            10.0,
            &[(10.0, 30.0), (40.0, 12.0), (55.0, 35.0)],
        );

        check(&mut canvas, &sketch, &small, None);
        check(&mut canvas, &sketch, &small, Some(&pen_live));
        check(&mut canvas, &sketch, &small, Some(&growing));
        check(&mut canvas, &sketch, &small, None);

        sketch.add(stroke(
            Pen::Pen,
            [0, 90, 255],
            4.0,
            &[(10.0, 20.0), (40.0, 20.0)],
        ));
        check(&mut canvas, &sketch, &small, Some(&pen_live));
        check(&mut canvas, &sketch, &small, None);
        sketch.add(stroke(
            Pen::Highlighter,
            [90, 255, 90],
            12.0,
            &[(30.0, 2.0), (33.0, 38.0)],
        ));
        check(&mut canvas, &sketch, &small, Some(&growing));

        assert!(sketch.undo());
        check(&mut canvas, &sketch, &small, Some(&pen_live));
        assert!(sketch.erase(Point { x: 25.0, y: 20.0 }, 1.0));
        sketch.end_erase();
        check(&mut canvas, &sketch, &small, None);
        assert!(sketch.undo());
        check(&mut canvas, &sketch, &small, Some(&growing));

        assert!(sketch.crop(Rect {
            x: 5,
            y: 5,
            w: 30,
            h: 20,
        }));
        check(&mut canvas, &sketch, &small, None);
        check(&mut canvas, &sketch, &large, Some(&pen_live));
        check(&mut canvas, &sketch, &large, Some(&growing));
        assert!(sketch.undo());
        check(&mut canvas, &sketch, &large, Some(&growing));
        check(&mut canvas, &sketch, &small, Some(&pen_live));
    }
}
