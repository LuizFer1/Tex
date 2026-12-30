use crate::picture::Picture;

/// Makes every pixel of `picture` outside the outline transparent (alpha 0 and RGB 0). `origin` is
/// the screen position of the picture's top-left pixel and `points` the outline in screen
/// coordinates, closed automatically and filled even-odd at the pixel centers. Fewer than three
/// points enclose nothing.
pub fn cut_lasso(picture: &mut Picture, origin: (i32, i32), points: &[(i32, i32)]) {
    let height = picture.height as usize;
    let stride = picture.width as usize * 4;
    if stride == 0 {
        return;
    }
    let (origin_x, origin_y) = (f64::from(origin.0), f64::from(origin.1));
    let mut crossings: Vec<Vec<f64>> = vec![Vec::new(); height];
    for (&a, &b) in points.iter().zip(points.iter().cycle().skip(1)) {
        let (top, bottom) = if a.1 < b.1 { (a, b) } else { (b, a) };
        if top.1 == bottom.1 {
            continue;
        }
        let (x0, y0) = (f64::from(top.0), f64::from(top.1));
        let (x1, y1) = (f64::from(bottom.0), f64::from(bottom.1));
        let slope = (x1 - x0) / (y1 - y0);
        let first = (y0 - origin_y - 0.5).ceil().max(0.0) as usize;
        let last = ((y1 - origin_y - 0.5).ceil().max(0.0) as usize).min(height);
        if first >= last {
            continue;
        }
        for (row, xs) in crossings.iter_mut().enumerate().take(last).skip(first) {
            let y = origin_y + row as f64 + 0.5;
            xs.push(x0 + (y - y0) * slope);
        }
    }
    for (line, mut xs) in picture.pixels.chunks_exact_mut(stride).zip(crossings) {
        xs.sort_by(f64::total_cmp);
        let (pairs, _) = xs.as_chunks::<2>();
        let mut cursor = 0;
        for span in pairs {
            let from = first_pixel(span[0], origin_x, stride / 4);
            let to = first_pixel(span[1], origin_x, stride / 4);
            if from > cursor {
                line[cursor * 4..from * 4].fill(0);
            }
            cursor = cursor.max(to);
        }
        line[cursor * 4..].fill(0);
    }
}

/// The first pixel whose center is at or right of `x`, within a row of `width` pixels.
fn first_pixel(x: f64, origin_x: f64, width: usize) -> usize {
    (x - origin_x - 0.5).ceil().clamp(0.0, width as f64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(width: u32, height: u32) -> Picture {
        Picture {
            width,
            height,
            pixels: [40, 80, 120, 255].repeat((width * height) as usize),
        }
    }

    fn map(picture: &Picture) -> Vec<String> {
        picture
            .pixels
            .chunks(picture.width as usize * 4)
            .map(|row| {
                row.chunks(4)
                    .map(|px| if px[3] == 0 { '.' } else { '#' })
                    .collect()
            })
            .collect()
    }

    fn rows(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    fn cut_away_pixels_are_black(picture: &Picture) -> bool {
        picture
            .pixels
            .chunks(4)
            .filter(|px| px[3] == 0)
            .all(|px| px[..3] == [0, 0, 0])
    }

    fn triangle(origin: (i32, i32)) -> Vec<(i32, i32)> {
        vec![(1, 1), (7, 1), (1, 5)]
            .into_iter()
            .map(|(x, y)| (origin.0 + x, origin.1 + y))
            .collect()
    }

    #[test]
    fn lasso_keeps_only_the_inside() {
        let mut picture = filled(8, 6);
        cut_lasso(&mut picture, (0, 0), &triangle((0, 0)));
        assert_eq!(
            map(&picture),
            rows(&[
                "........", ".#####..", ".####...", ".##.....", ".#......", "........"
            ])
        );
        assert!(cut_away_pixels_are_black(&picture));
    }

    #[test]
    fn a_u_shaped_outline_keeps_both_arms_and_the_bottom() {
        let outline = [
            (0, 0),
            (2, 0),
            (2, 4),
            (4, 4),
            (4, 0),
            (6, 0),
            (6, 6),
            (0, 6),
        ];
        let mut picture = filled(6, 6);
        cut_lasso(&mut picture, (0, 0), &outline);
        assert_eq!(
            map(&picture),
            rows(&["##..##", "##..##", "##..##", "##..##", "######", "######"])
        );
        assert!(cut_away_pixels_are_black(&picture));
    }

    #[test]
    fn the_direction_of_the_outline_does_not_matter() {
        let mut forward = filled(8, 6);
        cut_lasso(&mut forward, (0, 0), &triangle((0, 0)));
        let reversed: Vec<(i32, i32)> = triangle((0, 0)).into_iter().rev().collect();
        let mut backward = filled(8, 6);
        cut_lasso(&mut backward, (0, 0), &reversed);
        assert_eq!(forward, backward);
    }

    #[test]
    fn the_lasso_on_a_monitor_on_the_left_cuts_the_right_place() {
        let origin = (-1920, -300);
        let mut picture = filled(8, 6);
        cut_lasso(&mut picture, origin, &triangle(origin));
        assert_eq!(
            map(&picture),
            rows(&[
                "........", ".#####..", ".####...", ".##.....", ".#......", "........"
            ])
        );
    }

    #[test]
    fn a_degenerate_outline_keeps_nothing() {
        let mut none = filled(4, 4);
        cut_lasso(&mut none, (0, 0), &[]);
        assert!(none.pixels.iter().all(|&byte| byte == 0));

        let mut two = filled(4, 4);
        cut_lasso(&mut two, (0, 0), &[(0, 0), (4, 4)]);
        assert!(two.pixels.iter().all(|&byte| byte == 0));
    }

    #[test]
    fn an_outline_outside_the_picture_cuts_everything() {
        let mut picture = filled(4, 4);
        cut_lasso(&mut picture, (0, 0), &[(10, 10), (20, 10), (10, 20)]);
        assert!(picture.pixels.iter().all(|&byte| byte == 0));
    }

    #[test]
    fn a_picture_without_pixels_is_left_alone() {
        let mut picture = Picture {
            width: 0,
            height: 0,
            pixels: Vec::new(),
        };
        cut_lasso(&mut picture, (0, 0), &triangle((0, 0)));
        assert!(picture.pixels.is_empty());
    }
}
