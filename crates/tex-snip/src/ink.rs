use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{Picture, Rect};

/// A point in the original picture, in pixels. Pixel `(i, j)` covers `[i, i + 1) × [j, j + 1)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// The pen draws opaque ink; the highlighter multiplies its color over what is below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pen {
    Pen,
    Highlighter,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub pen: Pen,
    pub color: [u8; 3],
    pub width: f32,
    pub points: Vec<Point>,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub(crate) struct Snapshot {
    pub(crate) strokes: Vec<Rc<Stroke>>,
    pub(crate) crop: Rect,
}

/// The base picture being marked up: its strokes and crop, with the undo history. Undo states
/// share the strokes, so each one is cheap to keep.
pub struct Sketch {
    pub(crate) id: u64,
    pub(crate) base: Picture,
    states: Vec<Snapshot>,
    cursor: usize,
    clean: Option<usize>,
    erasing: bool,
}

impl Sketch {
    pub fn new(base: Picture) -> Sketch {
        let crop = Rect {
            x: 0,
            y: 0,
            w: base.width as i32,
            h: base.height as i32,
        };
        Sketch {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            base,
            states: vec![Snapshot {
                strokes: Vec::new(),
                crop,
            }],
            cursor: 0,
            clean: Some(0),
            erasing: false,
        }
    }

    pub fn crop_rect(&self) -> Rect {
        self.current().crop
    }

    /// One undo step. A stroke without points is ignored.
    pub fn add(&mut self, stroke: Stroke) {
        if stroke.points.is_empty() {
            return;
        }
        let mut strokes = self.current().strokes.clone();
        strokes.push(Rc::new(stroke));
        let crop = self.current().crop;
        self.record(Snapshot { strokes, crop });
    }

    /// Removes every stroke the eraser at `at` touches. Calls up to `end_erase` are one undo step;
    /// a call that touches nothing changes nothing and returns false.
    pub fn erase(&mut self, at: Point, radius: f32) -> bool {
        let current = self.current();
        let kept: Vec<Rc<Stroke>> = current
            .strokes
            .iter()
            .filter(|stroke| !touches(stroke, at, radius + stroke.width / 2.0))
            .cloned()
            .collect();
        if kept.len() == current.strokes.len() {
            return false;
        }
        let next = Snapshot {
            strokes: kept,
            crop: current.crop,
        };
        if self.erasing {
            self.states[self.cursor] = next;
        } else {
            self.record(next);
            self.erasing = true;
        }
        true
    }

    pub fn end_erase(&mut self) {
        self.erasing = false;
    }

    /// Crops to `rect`, in original-image pixels, limited to the current crop. False when that is
    /// empty or leaves the crop as it is.
    pub fn crop(&mut self, rect: Rect) -> bool {
        let Some(crop) = rect.intersect(&self.current().crop) else {
            return false;
        };
        if crop == self.current().crop {
            return false;
        }
        let strokes = self.current().strokes.clone();
        self.record(Snapshot { strokes, crop });
        true
    }

    pub fn undo(&mut self) -> bool {
        self.erasing = false;
        if !self.can_undo() {
            return false;
        }
        self.cursor -= 1;
        true
    }

    pub fn redo(&mut self) -> bool {
        self.erasing = false;
        if !self.can_redo() {
            return false;
        }
        self.cursor += 1;
        true
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.states.len()
    }

    pub fn is_dirty(&self) -> bool {
        self.clean != Some(self.cursor)
    }

    pub fn mark_clean(&mut self) {
        self.erasing = false;
        self.clean = Some(self.cursor);
    }

    pub(crate) fn current(&self) -> &Snapshot {
        &self.states[self.cursor]
    }

    /// Starts a new step after the cursor. The clean mark is lost when its state was in the redo
    /// part that this step drops.
    fn record(&mut self, next: Snapshot) {
        self.states.truncate(self.cursor + 1);
        if self.clean.is_some_and(|clean| clean > self.cursor) {
            self.clean = None;
        }
        self.states.push(next);
        self.cursor += 1;
        self.erasing = false;
    }
}

fn touches(stroke: &Stroke, at: Point, reach: f32) -> bool {
    match stroke.points.as_slice() {
        [] => false,
        [only] => distance_to_segment(at, *only, *only) <= reach,
        points => points
            .windows(2)
            .any(|pair| distance_to_segment(at, pair[0], pair[1]) <= reach),
    }
}

/// Distance from `p` to the segment `from`–`to`, in the units of the points.
pub(crate) fn distance_to_segment(p: Point, from: Point, to: Point) -> f32 {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((p.x - from.x) * dx + (p.y - from.y) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.x - (from.x + t * dx)).hypot(p.y - (from.y + t * dy))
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

    fn line(points: &[(f32, f32)]) -> Stroke {
        Stroke {
            pen: Pen::Pen,
            color: [200, 30, 30],
            width: 4.0,
            points: points.iter().map(|&(x, y)| Point { x, y }).collect(),
        }
    }

    fn at(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    #[test]
    fn an_empty_stroke_is_ignored() {
        let mut sketch = Sketch::new(blank(20, 20));
        sketch.add(Stroke {
            pen: Pen::Pen,
            color: [0, 0, 0],
            width: 2.0,
            points: Vec::new(),
        });
        assert!(!sketch.can_undo());
        assert!(!sketch.is_dirty());
    }

    #[test]
    fn erase_removes_the_whole_stroke_and_undo_brings_it_back() {
        let mut sketch = Sketch::new(blank(40, 40));
        sketch.add(line(&[(10.0, 10.0), (30.0, 10.0)]));
        assert!(!sketch.erase(at(20.0, 20.0), 1.0));
        assert!(sketch.erase(at(20.0, 12.0), 1.0));
        sketch.end_erase();
        assert!(sketch.current().strokes.is_empty());
        assert!(sketch.undo());
        assert_eq!(sketch.current().strokes.len(), 1);
    }

    #[test]
    fn an_erase_gesture_is_one_undo_step() {
        let mut sketch = Sketch::new(blank(40, 40));
        sketch.add(line(&[(5.0, 5.0), (15.0, 5.0)]));
        sketch.add(line(&[(5.0, 20.0), (15.0, 20.0)]));
        let steps = sketch.states.len();
        assert!(!sketch.erase(at(30.0, 30.0), 1.0));
        assert_eq!(sketch.states.len(), steps);
        assert!(sketch.erase(at(10.0, 5.0), 1.0));
        assert!(sketch.erase(at(10.0, 20.0), 1.0));
        sketch.end_erase();
        assert!(sketch.current().strokes.is_empty());
        assert!(sketch.undo());
        assert_eq!(sketch.current().strokes.len(), 2);
        assert!(sketch.undo());
        assert_eq!(sketch.current().strokes.len(), 1);
    }

    #[test]
    fn a_new_stroke_clears_redo() {
        let mut sketch = Sketch::new(blank(20, 20));
        sketch.add(line(&[(1.0, 1.0), (5.0, 1.0)]));
        sketch.add(line(&[(1.0, 9.0), (5.0, 9.0)]));
        assert!(sketch.undo());
        assert!(sketch.can_redo());
        sketch.add(line(&[(1.0, 15.0), (5.0, 15.0)]));
        assert!(!sketch.can_redo());
        assert!(!sketch.redo());
    }

    #[test]
    fn dirty_follows_the_last_clean_state() {
        let mut sketch = Sketch::new(blank(20, 20));
        assert!(!sketch.is_dirty());
        sketch.add(line(&[(1.0, 1.0), (5.0, 1.0)]));
        assert!(sketch.is_dirty());
        sketch.mark_clean();
        assert!(!sketch.is_dirty());
        sketch.add(line(&[(1.0, 9.0), (5.0, 9.0)]));
        assert!(sketch.is_dirty());
        assert!(sketch.undo());
        assert!(!sketch.is_dirty());
        assert!(sketch.redo());
        assert!(sketch.is_dirty());
        assert!(sketch.undo());
        sketch.add(line(&[(1.0, 15.0), (5.0, 15.0)]));
        assert!(sketch.is_dirty());
        assert!(sketch.undo());
        assert!(!sketch.is_dirty());
        assert!(sketch.undo());
        assert!(sketch.is_dirty());
        sketch.add(line(&[(1.0, 17.0), (5.0, 17.0)]));
        assert!(sketch.undo());
        assert!(sketch.is_dirty());
    }

    #[test]
    fn a_crop_stays_inside_the_current_one() {
        let mut sketch = Sketch::new(blank(100, 100));
        assert!(sketch.crop(Rect {
            x: 10,
            y: 10,
            w: 50,
            h: 50,
        }));
        assert!(!sketch.crop(Rect {
            x: 0,
            y: 0,
            w: 100,
            h: 100,
        }));
        assert!(sketch.crop(Rect {
            x: 40,
            y: 40,
            w: 100,
            h: 100,
        }));
        assert_eq!(
            sketch.crop_rect(),
            Rect {
                x: 40,
                y: 40,
                w: 20,
                h: 20,
            }
        );
        assert!(!sketch.crop(Rect {
            x: 0,
            y: 0,
            w: 10,
            h: 10,
        }));
        assert!(!sketch.crop(Rect {
            x: 45,
            y: 45,
            w: 0,
            h: 5,
        }));
        assert!(sketch.undo());
        assert_eq!(
            sketch.crop_rect(),
            Rect {
                x: 10,
                y: 10,
                w: 50,
                h: 50,
            }
        );
    }
}
