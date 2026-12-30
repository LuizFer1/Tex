/// The left and top edges belong to the rectangle; the right and bottom ones do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub const MIN_SELECTION: i32 = 3;

impl Rect {
    /// The rectangle between two corners, given in any order.
    pub fn from_corners(a: (i32, i32), b: (i32, i32)) -> Rect {
        Rect {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            w: a.0.saturating_sub(b.0).saturating_abs(),
            h: a.1.saturating_sub(b.1).saturating_abs(),
        }
    }

    pub fn contains(&self, p: (i32, i32)) -> bool {
        !self.is_empty()
            && p.0 >= self.x
            && p.0 < self.right()
            && p.1 >= self.y
            && p.1 < self.bottom()
    }

    pub fn intersect(&self, other: &Rect) -> Option<Rect> {
        if self.is_empty() || other.is_empty() {
            return None;
        }
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        (right > x && bottom > y).then(|| Rect {
            x,
            y,
            w: right.saturating_sub(x),
            h: bottom.saturating_sub(y),
        })
    }

    /// An empty rectangle does not count: the other one is returned as it is.
    pub fn union(&self, other: &Rect) -> Rect {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect {
            x,
            y,
            w: self.right().max(other.right()).saturating_sub(x),
            h: self.bottom().max(other.bottom()).saturating_sub(y),
        }
    }

    pub fn inflate(&self, by: i32) -> Rect {
        Rect {
            x: self.x.saturating_sub(by),
            y: self.y.saturating_sub(by),
            w: self.w.saturating_add(by.saturating_mul(2)).max(0),
            h: self.h.saturating_add(by.saturating_mul(2)).max(0),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    fn right(&self) -> i32 {
        self.x.saturating_add(self.w)
    }

    fn bottom(&self) -> i32 {
        self.y.saturating_add(self.h)
    }
}

/// The rectangle dragged from `a` to `b`, cut to `bounds`. `None` when it is smaller than
/// `MIN_SELECTION` on either side, so a click selects nothing.
pub fn selection(a: (i32, i32), b: (i32, i32), bounds: &Rect) -> Option<Rect> {
    let rect = Rect::from_corners(a, b).intersect(bounds)?;
    (rect.w >= MIN_SELECTION && rect.h >= MIN_SELECTION).then_some(rect)
}

/// Index of the first window holding `p`, so the list is ordered from the top down.
pub fn window_at(windows: &[Rect], p: (i32, i32)) -> Option<usize> {
    windows.iter().position(|window| window.contains(p))
}

/// The smallest rectangle holding every point, the last pixel included. Empty for no points.
pub fn bounds(points: &[(i32, i32)]) -> Rect {
    let Some(&(first_x, first_y)) = points.first() else {
        return Rect::default();
    };
    let (mut left, mut top, mut right, mut bottom) = (first_x, first_y, first_x, first_y);
    for &(x, y) in points {
        left = left.min(x);
        top = top.min(y);
        right = right.max(x);
        bottom = bottom.max(y);
    }
    Rect {
        x: left,
        y: top,
        w: right.saturating_sub(left).saturating_add(1),
        h: bottom.saturating_sub(top).saturating_add(1),
    }
}

/// Where a label of `label` size (width, height) goes: 6 px above the selection, or inside its top
/// edge when there is no room above. The label is kept on `screen`.
pub fn label_origin(selection: &Rect, label: (i32, i32), screen: &Rect) -> (i32, i32) {
    const GAP: i32 = 6;
    let above = selection.y.saturating_sub(GAP).saturating_sub(label.1);
    let y = if above >= screen.y {
        above
    } else {
        selection.y.saturating_add(GAP)
    };
    (
        keep_inside(selection.x, label.0, screen.x, screen.w),
        keep_inside(y, label.1, screen.y, screen.h),
    )
}

fn keep_inside(value: i32, size: i32, start: i32, extent: i32) -> i32 {
    let last = start.saturating_add(extent).saturating_sub(size).max(start);
    value.clamp(start, last)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        x: 0,
        y: 0,
        w: 1920,
        h: 1080,
    };

    #[test]
    fn corners_in_any_order_give_the_same_rect() {
        let expected = Rect {
            x: 10,
            y: 20,
            w: 30,
            h: 40,
        };
        assert_eq!(Rect::from_corners((10, 20), (40, 60)), expected);
        assert_eq!(Rect::from_corners((40, 60), (10, 20)), expected);
        assert_eq!(Rect::from_corners((40, 20), (10, 60)), expected);
        assert_eq!(Rect::from_corners((10, 60), (40, 20)), expected);
        assert_eq!(selection((40, 60), (10, 20), &SCREEN), Some(expected));
        assert_eq!(selection((10, 20), (40, 60), &SCREEN), Some(expected));
        assert_eq!(selection((10, 60), (40, 20), &SCREEN), Some(expected));
    }

    #[test]
    fn the_far_edges_are_outside_the_rect() {
        let rect = Rect::from_corners((10, 20), (40, 60));
        assert!(rect.contains((39, 59)));
        assert!(!rect.contains((40, 59)));
        assert!(!rect.contains((39, 60)));
        assert!(!rect.contains((9, 20)));
    }

    #[test]
    fn a_monitor_on_the_left_or_above_has_negative_coordinates() {
        let left = Rect {
            x: -1920,
            y: 0,
            w: 1920,
            h: 1080,
        };
        let above = Rect {
            x: 0,
            y: -1080,
            w: 1920,
            h: 1080,
        };
        assert_eq!(
            selection((-1900, 100), (-1800, 300), &left),
            Some(Rect {
                x: -1900,
                y: 100,
                w: 100,
                h: 200
            })
        );
        assert_eq!(
            selection((300, -20), (100, -900), &above),
            Some(Rect {
                x: 100,
                y: -900,
                w: 200,
                h: 880
            })
        );
        assert_eq!(selection((-1900, 100), (-1800, 300), &above), None);
    }

    #[test]
    fn a_click_is_not_a_selection() {
        assert_eq!(selection((100, 100), (100, 100), &SCREEN), None);
        assert_eq!(selection((100, 100), (102, 102), &SCREEN), None);
        assert_eq!(selection((100, 100), (200, 102), &SCREEN), None);
        assert_eq!(
            selection((100, 100), (103, 103), &SCREEN),
            Some(Rect {
                x: 100,
                y: 100,
                w: 3,
                h: 3
            })
        );
    }

    #[test]
    fn the_selection_is_cut_to_the_bounds() {
        assert_eq!(
            selection((-50, 100), (300, 400), &SCREEN),
            Some(Rect {
                x: 0,
                y: 100,
                w: 300,
                h: 300
            })
        );
        assert_eq!(
            selection((1900, 1000), (2500, 2000), &SCREEN),
            Some(Rect {
                x: 1900,
                y: 1000,
                w: 20,
                h: 80
            })
        );
        assert_eq!(selection((-500, -500), (-100, -100), &SCREEN), None);
    }

    #[test]
    fn the_top_window_wins() {
        let windows = [
            Rect {
                x: 0,
                y: 0,
                w: 100,
                h: 100,
            },
            Rect {
                x: 50,
                y: 50,
                w: 100,
                h: 100,
            },
        ];
        assert_eq!(window_at(&windows, (60, 60)), Some(0));
        assert_eq!(window_at(&windows, (120, 120)), Some(1));
        assert_eq!(window_at(&windows, (100, 0)), None);
        assert_eq!(window_at(&[], (0, 0)), None);
    }

    #[test]
    fn bounds_include_the_last_pixel() {
        assert_eq!(
            bounds(&[(5, 9), (2, 12), (8, 3)]),
            Rect {
                x: 2,
                y: 3,
                w: 7,
                h: 10
            }
        );
        assert!(bounds(&[]).is_empty());
    }

    #[test]
    fn label_sits_above_the_selection() {
        let selection = Rect {
            x: 500,
            y: 400,
            w: 300,
            h: 200,
        };
        assert_eq!(label_origin(&selection, (120, 24), &SCREEN), (500, 370));
    }

    #[test]
    fn label_moves_inside_at_the_top() {
        let selection = Rect {
            x: 500,
            y: 10,
            w: 300,
            h: 200,
        };
        assert_eq!(label_origin(&selection, (120, 24), &SCREEN), (500, 16));
    }

    #[test]
    fn label_stays_on_its_screen() {
        let left = Rect {
            x: -1920,
            y: 0,
            w: 1920,
            h: 1080,
        };
        let selection = Rect {
            x: -1900,
            y: 300,
            w: 200,
            h: 200,
        };
        assert_eq!(label_origin(&selection, (120, 24), &left), (-1900, 270));
        let near_right = Rect {
            x: -50,
            y: 300,
            w: 50,
            h: 200,
        };
        assert_eq!(label_origin(&near_right, (120, 24), &left), (-120, 270));
    }

    #[test]
    fn rect_operations_treat_the_far_edges_as_outside() {
        let a = Rect {
            x: 0,
            y: 0,
            w: 10,
            h: 10,
        };
        let b = Rect {
            x: 5,
            y: 5,
            w: 10,
            h: 10,
        };
        assert_eq!(
            a.intersect(&b),
            Some(Rect {
                x: 5,
                y: 5,
                w: 5,
                h: 5
            })
        );
        assert_eq!(
            a.intersect(&Rect {
                x: 10,
                y: 0,
                w: 5,
                h: 5
            }),
            None
        );
        assert_eq!(
            a.union(&b),
            Rect {
                x: 0,
                y: 0,
                w: 15,
                h: 15
            }
        );
        assert_eq!(a.union(&Rect::default()), a);
        assert_eq!(Rect::default().union(&b), b);
        assert_eq!(
            a.inflate(2),
            Rect {
                x: -2,
                y: -2,
                w: 14,
                h: 14
            }
        );
        assert!(Rect::default().is_empty());
        assert!(!a.is_empty());
    }

    #[test]
    fn extreme_coordinates_do_not_panic() {
        let huge = Rect::from_corners((i32::MIN, i32::MIN), (i32::MAX, i32::MAX));
        let _ = huge.intersect(&huge);
        let _ = huge.union(&Rect::default());
        let _ = huge.inflate(i32::MAX);
        let _ = huge.contains((i32::MAX, i32::MAX));
        let _ = selection((i32::MIN, 0), (i32::MAX, 10), &SCREEN);
        let _ = label_origin(&huge, (i32::MAX, i32::MAX), &SCREEN);
        let _ = bounds(&[(i32::MIN, i32::MAX), (i32::MAX, i32::MIN)]);
    }
}
