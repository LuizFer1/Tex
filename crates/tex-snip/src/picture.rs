use crate::geometry::Rect;

/// RGBA pixels, rows from the top, four bytes per pixel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Picture {
    /// `bgrx` holds the whole `frame` from the top down, four bytes per pixel. The picture is `part`
    /// clipped to `frame`; its top-left pixel is that clipped rect's corner. `None` when the clipped
    /// part is empty or the buffer does not match the frame.
    pub fn from_bgrx(bgrx: &[u8], frame: &Rect, part: &Rect) -> Option<Picture> {
        if frame.is_empty() {
            return None;
        }
        let frame_stride = usize::try_from(frame.w).ok()?.checked_mul(4)?;
        let frame_rows = usize::try_from(frame.h).ok()?;
        if bgrx.len() != frame_stride.checked_mul(frame_rows)? {
            return None;
        }
        let clipped = frame.intersect(part)?;
        let width = usize::try_from(clipped.w).ok()?;
        let height = usize::try_from(clipped.h).ok()?;
        let first_row = usize::try_from(clipped.y - frame.y).ok()?;
        let first_column = usize::try_from(clipped.x - frame.x).ok()?;
        let mut pixels = Vec::with_capacity(width * height * 4);
        for row in 0..height {
            let start = (first_row + row) * frame_stride + first_column * 4;
            for bgra in bgrx[start..start + width * 4].as_chunks::<4>().0 {
                pixels.extend_from_slice(&[bgra[2], bgra[1], bgra[0], 255]);
            }
        }
        Some(Picture {
            width: u32::try_from(clipped.w).ok()?,
            height: u32::try_from(clipped.h).ok()?,
            pixels,
        })
    }

    /// Every pixel laid over white, so the result has no transparency.
    pub fn over_white(&self) -> Picture {
        let pixels = self
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|px| {
                let alpha = u32::from(px[3]);
                let mix = |channel: u8| {
                    ((u32::from(channel) * alpha + 255 * (255 - alpha) + 127) / 255) as u8
                };
                [mix(px[0]), mix(px[1]), mix(px[2]), 255]
            })
            .collect();
        Picture {
            width: self.width,
            height: self.height,
            pixels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked_frame(frame: &Rect) -> Vec<u8> {
        (0..frame.w * frame.h)
            .flat_map(|i| [i as u8, (i >> 8) as u8, (i >> 16) as u8, 0])
            .collect()
    }

    fn expected(frame: &Rect, part: &Rect) -> Picture {
        let mut pixels = Vec::new();
        for y in part.y..part.y + part.h {
            for x in part.x..part.x + part.w {
                let index = ((y - frame.y) * frame.w + (x - frame.x)) as u32;
                pixels.extend_from_slice(&[
                    (index >> 16) as u8,
                    (index >> 8) as u8,
                    index as u8,
                    255,
                ]);
            }
        }
        Picture {
            width: part.w as u32,
            height: part.h as u32,
            pixels,
        }
    }

    #[test]
    fn a_monitor_on_the_left_has_negative_coordinates() {
        let frame = Rect {
            x: -1920,
            y: 0,
            w: 1920,
            h: 1080,
        };
        let part = Rect {
            x: -1000,
            y: 100,
            w: 50,
            h: 20,
        };
        let picture = Picture::from_bgrx(&marked_frame(&frame), &frame, &part).unwrap();
        assert_eq!(picture, expected(&frame, &part));
    }

    #[test]
    fn a_monitor_above_has_negative_coordinates() {
        let frame = Rect {
            x: 0,
            y: -1080,
            w: 1920,
            h: 1080,
        };
        let part = Rect {
            x: 300,
            y: -900,
            w: 40,
            h: 30,
        };
        let picture = Picture::from_bgrx(&marked_frame(&frame), &frame, &part).unwrap();
        assert_eq!(picture, expected(&frame, &part));
    }

    #[test]
    fn a_part_outside_the_frame_is_clipped() {
        let frame = Rect {
            x: 0,
            y: 0,
            w: 100,
            h: 50,
        };
        let part = Rect {
            x: 90,
            y: 40,
            w: 30,
            h: 30,
        };
        let clipped = Rect {
            x: 90,
            y: 40,
            w: 10,
            h: 10,
        };
        let picture = Picture::from_bgrx(&marked_frame(&frame), &frame, &part).unwrap();
        assert_eq!(picture, expected(&frame, &clipped));

        let corner = Rect {
            x: -10,
            y: -10,
            w: 20,
            h: 20,
        };
        let picture = Picture::from_bgrx(&marked_frame(&frame), &frame, &corner).unwrap();
        assert_eq!(
            picture,
            expected(
                &frame,
                &Rect {
                    x: 0,
                    y: 0,
                    w: 10,
                    h: 10
                }
            )
        );
    }

    #[test]
    fn an_empty_or_outside_part_or_a_wrong_buffer_is_none() {
        let frame = Rect {
            x: 0,
            y: 0,
            w: 4,
            h: 4,
        };
        let bytes = marked_frame(&frame);
        let outside = Rect {
            x: 10,
            y: 10,
            w: 2,
            h: 2,
        };
        let empty = Rect {
            x: 0,
            y: 0,
            w: 0,
            h: 3,
        };
        assert_eq!(Picture::from_bgrx(&bytes, &frame, &outside), None);
        assert_eq!(Picture::from_bgrx(&bytes, &frame, &empty), None);
        assert_eq!(Picture::from_bgrx(&bytes[..10], &frame, &frame), None);
        assert_eq!(Picture::from_bgrx(&[], &Rect::default(), &frame), None);
    }

    #[test]
    fn over_white_flattens_transparency() {
        let picture = Picture {
            width: 3,
            height: 1,
            pixels: vec![10, 20, 30, 255, 10, 20, 30, 0, 0, 0, 0, 128],
        };
        let flat = picture.over_white();
        assert_eq!(flat.width, 3);
        assert_eq!(flat.height, 1);
        assert_eq!(&flat.pixels[0..4], &[10, 20, 30, 255]);
        assert_eq!(&flat.pixels[4..8], &[255, 255, 255, 255]);
        assert_eq!(&flat.pixels[8..12], &[127, 127, 127, 255]);
    }
}
