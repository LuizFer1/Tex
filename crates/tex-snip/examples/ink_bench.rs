use std::hint::black_box;
use std::time::{Duration, Instant};

use tex_snip::{Canvas, Pen, Picture, Point, Sketch, Stroke, View};

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const STROKES: usize = 50;
const POINTS: usize = 200;

struct Random(u32);

impl Random {
    fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / 16_777_216.0
    }
}

fn millis(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

fn random_stroke(random: &mut Random, index: usize) -> Stroke {
    let (pen, widths, color) = if index.is_multiple_of(2) {
        (Pen::Pen, [3.0, 6.0, 12.0], [229, 53, 43])
    } else {
        (Pen::Highlighter, [14.0, 24.0, 36.0], [255, 227, 77])
    };
    let mut x = random.unit() * WIDTH as f32;
    let mut y = random.unit() * HEIGHT as f32;
    let mut points = Vec::with_capacity(POINTS);
    for _ in 0..POINTS {
        points.push(Point { x, y });
        x = (x + (random.unit() - 0.5) * 40.0).clamp(0.0, WIDTH as f32);
        y = (y + (random.unit() - 0.5) * 40.0).clamp(0.0, HEIGHT as f32);
    }
    Stroke {
        pen,
        color,
        width: widths[index % 3],
        points,
    }
}

fn main() {
    let base = Picture {
        width: WIDTH,
        height: HEIGHT,
        pixels: (0..WIDTH * HEIGHT)
            .flat_map(|i| {
                [
                    (i % WIDTH * 255 / WIDTH) as u8,
                    (i / WIDTH * 255 / HEIGHT) as u8,
                    160,
                    255,
                ]
            })
            .collect(),
    };
    let mut sketch = Sketch::new(base);
    let mut random = Random(7);
    for index in 0..STROKES {
        sketch.add(random_stroke(&mut random, index));
    }

    let shown = View {
        scale: 0.625,
        x: 0.0,
        y: -12.5,
        width: 1200,
        height: 700,
    };
    let mut canvas = Canvas::new();
    let start = Instant::now();
    black_box(canvas.draw(&sketch, &shown, None));
    println!("first draw: {:.2} ms", millis(start.elapsed()));

    let lives = [
        ("live pen 12 px", Pen::Pen, 12.0, [229, 53, 43]),
        (
            "live highlighter 36 px",
            Pen::Highlighter,
            36.0,
            [255, 227, 77],
        ),
    ];
    for (label, pen, width, color) in lives {
        let mut live = Stroke {
            pen,
            color,
            width,
            points: Vec::new(),
        };
        let (mut total, mut worst) = (Duration::ZERO, Duration::ZERO);
        for step in 0..POINTS {
            let t = step as f32;
            live.points.push(Point {
                x: 100.0 + t * 8.0,
                y: (t * 0.31).sin() * 300.0 + 500.0,
            });
            let start = Instant::now();
            black_box(canvas.draw(&sketch, &shown, Some(&live)));
            let took = start.elapsed();
            total += took;
            worst = worst.max(took);
        }
        println!(
            "{label}: average {:.2} ms, worst {:.2} ms",
            millis(total / POINTS as u32),
            millis(worst)
        );
    }

    let start = Instant::now();
    for _ in 0..5 {
        black_box(sketch.render());
    }
    println!("full render: average {:.2} ms", millis(start.elapsed() / 5));
}
