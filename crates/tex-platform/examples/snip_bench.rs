//! Times the frozen screen with fabricated pixels in memory: no window, no screen capture.
//!
//! `cargo run --release -p tex-platform --example snip_bench`

use std::hint::black_box;
use std::time::{Duration, Instant};

use tex_platform::{FrozenScreen, Offscreen, Rect, SnipColors};

const COLORS: SnipColors = SnipColors {
    line: 0x002f_6bff,
    label: 0x1a1a1a,
    label_ink: 0xffffff,
};
const RUNS: usize = 10;

fn pattern(width: i32, height: i32) -> Vec<u8> {
    (0..width * height)
        .flat_map(|index| {
            let (x, y) = (index % width, index / width);
            let value = ((((x * 7 + 3) & 0xff) as u32) << 16)
                | ((((y * 5 + 1) & 0xff) as u32) << 8)
                | ((x ^ y) & 0xff) as u32;
            value.to_le_bytes()
        })
        .collect()
}

fn millis(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

fn report(label: &str, times: &[Duration]) {
    let best = times.iter().min().copied().unwrap_or_default();
    let worst = times.iter().max().copied().unwrap_or_default();
    let average = times.iter().sum::<Duration>() / times.len().max(1) as u32;
    println!(
        "  {label}: best {:.2} ms, average {:.2} ms, worst {:.2} ms",
        millis(best),
        millis(average),
        millis(worst)
    );
}

fn main() {
    for (width, height) in [(1920, 1080), (3840, 2160)] {
        println!("{width}x{height}");
        let frame = Rect {
            x: 0,
            y: 0,
            w: width,
            h: height,
        };
        let bytes = pattern(width, height);
        let build = || {
            FrozenScreen::from_bgrx(&bytes, frame, Vec::new(), vec![(frame, 96)])
                .expect("the pattern matches the frame")
        };

        let mut prepare = Vec::with_capacity(RUNS);
        for _ in 0..RUNS {
            let start = Instant::now();
            black_box(build());
            prepare.push(start.elapsed());
        }
        report("prepare (copy and dim)", &prepare);

        let mut offscreen = Offscreen::new(build(), COLORS).expect("memory for the canvas");
        let start_point = (width / 10, height / 10);
        offscreen.select(start_point, (width / 2, height / 2));
        offscreen.redraw(&[frame]);

        let mut typical = Vec::with_capacity(RUNS);
        for step in 0..RUNS as i32 {
            let end = (width / 2 + step * 13, height / 2 + step * 7);
            let dirty = offscreen.select(start_point, end);
            let start = Instant::now();
            offscreen.redraw(&dirty);
            typical.push(start.elapsed());
        }
        report("redraw, selection of a third of the screen", &typical);

        let mut full = Vec::with_capacity(RUNS);
        for step in 0..RUNS as i32 {
            let dirty = offscreen.select((0, 0), (width - 1 - step, height - 1));
            let start = Instant::now();
            offscreen.redraw(&dirty);
            full.push(start.elapsed());
        }
        report("redraw, full-screen selection", &full);
    }
}
