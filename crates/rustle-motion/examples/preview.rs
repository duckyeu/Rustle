//! Renders the DJ swoosh over a sketch of the window, without any interface framework:
//! `preview <output file> <frames per second>`. Writes raw 800 x 500 RGB frames.

use rustle_motion::{GUST_LEAVES, LeafPose, Motion, RIBBONS, Spring, Swoosh, SwooshFrame};

const W: usize = 800;
const H: usize = 500;
/// Rendered larger and averaged down, for smooth edges.
const SS: usize = 2;
const TOP: f32 = 36.0;
const BOTTOM: f32 = 436.0;
const BUTTON_X: f32 = 0.70;
const OPEN_AT: f64 = 0.25;
const CLOSE_AT: f64 = 2.1;
const LENGTH: f64 = 2.9;

type Rgb = [f32; 3];
const WINDOW: Rgb = [18.0, 15.0, 14.0];
const PANEL: Rgb = [26.0, 22.0, 20.0];
const RAISED: Rgb = [46.0, 39.0, 35.0];
const TEXT: Rgb = [246.0, 239.0, 234.0];
const MUTED: Rgb = [120.0, 109.0, 101.0];
const COPPER: Rgb = [240.0, 138.0, 93.0];
const RIBBON: [Rgb; RIBBONS] = [[156.0, 61.0, 22.0], COPPER, [255.0, 185.0, 138.0]];

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
}

struct Canvas {
    pixels: Vec<Rgb>,
}

impl Canvas {
    fn new() -> Self {
        Self {
            pixels: vec![WINDOW; W * SS * H * SS],
        }
    }

    /// Paints every sample inside a box for which `shade` returns a color and opacity.
    fn paint(&mut self, area: [f32; 4], shade: impl Fn(f32, f32) -> Option<(Rgb, f32)>) {
        let scale = SS as f32;
        let clip = |v: f32, max: usize| (v * scale).clamp(0.0, (max * SS) as f32) as usize;
        for row in clip(area[1], H)..clip(area[3].ceil(), H) {
            for column in clip(area[0], W)..clip(area[2].ceil(), W) {
                let (x, y) = ((column as f32 + 0.5) / scale, (row as f32 + 0.5) / scale);
                if let Some((color, opacity)) = shade(x, y) {
                    let pixel = &mut self.pixels[row * W * SS + column];
                    *pixel = mix(*pixel, color, opacity);
                }
            }
        }
    }

    fn rounded(&mut self, [x0, y0, x1, y1]: [f32; 4], radius: f32, color: Rgb, opacity: f32) {
        self.paint([x0, y0, x1, y1], |x, y| {
            let dx = ((x - (x0 + x1) / 2.0).abs() - (x1 - x0) / 2.0 + radius).max(0.0);
            let dy = ((y - (y0 + y1) / 2.0).abs() - (y1 - y0) / 2.0 + radius).max(0.0);
            (dx.hypot(dy) <= radius).then_some((color, opacity))
        });
    }

    /// A leaf of the given length around its centre, only where `visible` allows it.
    fn leaf(
        &mut self,
        (cx, cy): (f32, f32),
        length: f32,
        pose: LeafPose,
        colors: [Rgb; 2],
        visible: impl Fn(f32, f32) -> bool,
    ) {
        let length = length * pose.size;
        let (sin, cos) = pose.angle.sin_cos();
        let reach = length * 0.6;
        self.paint([cx - reach, cy - reach, cx + reach, cy + reach], |x, y| {
            let (dx, dy) = ((x - cx) / length, (y - cy) / length);
            let along = 0.5 + dx * sin - dy * cos;
            let across = dx * cos + dy * sin + 0.10 * along * (1.0 - along);
            let half = 0.15 * (std::f32::consts::PI * along.clamp(0.0, 1.0).powf(0.78)).sin();
            ((0.0..=1.0).contains(&along) && across.abs() < half && visible(x, y))
                .then(|| (mix(colors[0], colors[1], along), pose.opacity))
        });
    }
}

/// The window as it looks with the DJ closed. Shapes stand in for text and artwork.
fn page() -> Canvas {
    let mut c = Canvas::new();
    for panel in [
        [8.0, 36.0, 196.0, 428.0],
        [204.0, 36.0, 604.0, 428.0],
        [612.0, 36.0, 792.0, 428.0],
    ] {
        c.rounded(panel, 14.0, PANEL, 1.0);
    }
    for i in 0..8 {
        let y = 56.0 + 44.0 * i as f32;
        c.rounded([20.0, y, 52.0, y + 32.0], 4.0, hue(i), 1.0);
        c.rounded(
            [62.0, y + 6.0, 130.0 + 12.0 * (i % 3) as f32, y + 13.0],
            3.5,
            TEXT,
            0.75,
        );
        c.rounded(
            [62.0, y + 20.0, 110.0 + 9.0 * (i % 4) as f32, y + 25.0],
            2.5,
            MUTED,
            0.8,
        );
    }
    for row in 0..2 {
        for column in 0..4 {
            let (x, y) = (220.0 + 94.0 * column as f32, 92.0 + 160.0 * row as f32);
            c.rounded(
                [x, y, x + 82.0, y + 82.0],
                4.0,
                hue(row * 4 + column + 3),
                1.0,
            );
            c.rounded([x, y + 92.0, x + 62.0, y + 99.0], 3.5, TEXT, 0.75);
            c.rounded([x, y + 106.0, x + 44.0, y + 111.0], 2.5, MUTED, 0.8);
        }
    }
    c.rounded([220.0, 54.0, 350.0, 68.0], 5.0, TEXT, 0.9);
    c.rounded([628.0, 54.0, 776.0, 202.0], 8.0, hue(5), 1.0);
    c.rounded([628.0, 218.0, 730.0, 228.0], 4.0, TEXT, 0.85);
    c.rounded([628.0, 238.0, 694.0, 245.0], 3.0, MUTED, 0.8);
    c
}

/// Muted stand-ins for album covers.
fn hue(index: usize) -> Rgb {
    let colors = [
        [96, 74, 92],
        [66, 92, 104],
        [130, 92, 62],
        [84, 98, 78],
        [112, 62, 58],
        [70, 74, 108],
    ];
    colors[index % colors.len()].map(|c: i32| c as f32)
}

fn draw(page: &Canvas, frame: &SwooshFrame, press: f32) -> Vec<u8> {
    let mut c = Canvas::new();
    let backdrop = frame.backdrop();
    // The page shrinks away and darkens behind the stage. The title bar stays put.
    c.paint([0.0, TOP, W as f32, BOTTOM], |x, y| {
        let (cx, cy) = (W as f32 / 2.0, (TOP + BOTTOM) / 2.0);
        let from_x = cx + (x - cx) / backdrop.scale;
        let from_y = cy + (y - cy) / backdrop.scale;
        let inside = (0.0..W as f32).contains(&from_x) && (0.0..H as f32).contains(&from_y);
        let (sx, sy) = ((from_x * SS as f32) as usize, (from_y * SS as f32) as usize);
        inside.then(|| {
            (
                mix(page.pixels[sy * W * SS + sx], [0.0; 3], backdrop.dim),
                1.0,
            )
        })
    });

    let height = BOTTOM - TOP;
    let up = |y: f32| (BOTTOM - y) / height;
    if frame.is_visible() {
        let columns: Vec<[f32; RIBBONS + 1]> = (0..W * SS)
            .map(|i| {
                let x = (i as f32 + 0.5) / (W * SS) as f32;
                std::array::from_fn(|r| {
                    if r == 0 {
                        frame.edge(x)
                    } else {
                        frame.ribbon(r - 1, x)
                    }
                })
            })
            .collect();
        c.paint([0.0, TOP, W as f32, BOTTOM], |x, y| {
            let heights = &columns[(x * SS as f32) as usize];
            let layer = heights.iter().position(|&h| up(y) <= h)?;
            if layer > 0 {
                return Some((RIBBON[layer - 1], 1.0));
            }
            let glow = 1.0 - ((x / W as f32 - 0.5) * 1.5).hypot((up(y) - 0.60) * 1.3);
            let ground = mix([24.0, 17.0, 15.0], [44.0, 28.0, 22.0], up(y));
            Some((
                mix(ground, [138.0, 66.0, 38.0], glow.max(0.0).powi(2) * 0.55),
                1.0,
            ))
        });

        let on_stage = |x: f32, y: f32| up(y) <= columns[(x * SS as f32) as usize][0];
        // The three leaves of the mark: centre, angle, length and color of each.
        let mark = [
            (
                -34.0,
                12.0,
                -0.19,
                74.0,
                [[156.0, 61.0, 22.0], [216.0, 108.0, 63.0]],
            ),
            (
                0.0,
                -14.0,
                0.11,
                124.0,
                [[208.0, 95.0, 51.0], [248.0, 156.0, 112.0]],
            ),
            (
                42.0,
                6.0,
                0.39,
                92.0,
                [[238.0, 149.0, 101.0], [255.0, 203.0, 166.0]],
            ),
        ];
        for (i, (dx, dy, angle, length, colors)) in mark.into_iter().enumerate() {
            let pose = frame.mark_leaf(i);
            let center = (400.0 + dx + pose.x * W as f32, 178.0 + dy - pose.y * height);
            let pose = LeafPose {
                angle: pose.angle + angle,
                ..pose
            };
            c.leaf(center, length, pose, colors, on_stage);
        }
        let lines = [
            (150.0, 9.0, TEXT),
            (230.0, 6.0, MUTED),
            (190.0, 6.0, MUTED),
            (118.0, 30.0, COPPER),
        ];
        let mut y = 282.0;
        for (i, (width, tall, color)) in lines.into_iter().enumerate() {
            let item = frame.item(i);
            let top = y + item.offset * 26.0;
            let radius = if i == 3 { 10.0 } else { tall / 2.0 };
            c.rounded(
                [400.0 - width / 2.0, top, 400.0 + width / 2.0, top + tall],
                radius,
                color,
                item.opacity,
            );
            y += tall + 14.0;
        }
        for i in 0..GUST_LEAVES {
            let pose = frame.gust_leaf(i);
            let color = RIBBON[i % RIBBONS];
            let center = (pose.x * W as f32, BOTTOM - pose.y * height);
            c.leaf(
                center,
                26.0,
                pose,
                [color, mix(color, TEXT, 0.35)],
                |_, y| y > TOP && y < BOTTOM,
            );
        }
    }

    // The player bar stays in front of everything, because the gust comes out of it.
    c.rounded([0.0, BOTTOM, W as f32, H as f32], 0.0, WINDOW, 1.0);
    c.rounded([16.0, 448.0, 56.0, 488.0], 4.0, hue(5), 1.0);
    c.rounded([66.0, 457.0, 150.0, 465.0], 4.0, TEXT, 0.85);
    c.rounded([66.0, 472.0, 122.0, 478.0], 3.0, MUTED, 0.8);
    for (x, size) in [(336.0, 22.0), (382.0, 36.0), (442.0, 22.0)] {
        let color = if size > 30.0 { TEXT } else { MUTED };
        c.rounded(
            [x, 468.0 - size / 2.0, x + size, 468.0 + size / 2.0],
            size * 0.28,
            color,
            0.9,
        );
    }
    c.rounded([640.0, 465.5, 776.0, 470.5], 2.5, RAISED, 1.0);
    c.rounded([640.0, 465.5, 730.0, 470.5], 2.5, TEXT, 0.8);
    let (bx, glow) = (BUTTON_X * W as f32, frame.glow());
    c.paint([bx - 90.0, BOTTOM, bx + 90.0, H as f32], |x, y| {
        let strength = 1.0 - ((x - bx) / 90.0).hypot((y - 468.0) / 60.0);
        (strength > 0.0).then_some((COPPER, strength * strength * 0.7 * glow))
    });
    let half = 20.0 * (1.0 - 0.13 * press);
    c.rounded(
        [bx - half, 468.0 - half, bx + half, 468.0 + half],
        half * 0.5,
        COPPER,
        1.0,
    );
    let still = LeafPose {
        x: 0.0,
        y: 0.0,
        angle: 0.0,
        size: 1.0 - 0.13 * press,
        opacity: 1.0,
    };
    for (dx, dy, angle, length) in [
        (-7.5, 2.5, -0.2, 14.0),
        (0.0, -1.5, 0.1, 23.0),
        (8.0, 1.5, 0.4, 17.0),
    ] {
        c.leaf(
            (bx + dx, 468.0 + dy),
            length,
            LeafPose { angle, ..still },
            [[43.0, 22.0, 12.0]; 2],
            |_, _| true,
        );
    }

    let mut bytes = Vec::with_capacity(W * H * 3);
    for row in 0..H {
        for column in 0..W {
            let mut sum = [0.0; 3];
            for i in 0..SS * SS {
                let sample = c.pixels[(row * SS + i / SS) * W * SS + column * SS + i % SS];
                sum = std::array::from_fn(|k| sum[k] + sample[k]);
            }
            bytes.extend(sum.map(|v| (v / (SS * SS) as f32).round() as u8));
        }
    }
    bytes
}

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("output file");
    let rate: f64 = args
        .next()
        .and_then(|a| a.parse().ok())
        .expect("frames per second");

    let (mut opening, mut closing) = (Swoosh::default(), Swoosh::default());
    opening.set_open(OPEN_AT, true, BUTTON_X, false);
    closing.set_open(OPEN_AT, true, BUTTON_X, false);
    closing.set_open(CLOSE_AT, false, BUTTON_X, false);
    let page = page();
    let total = (LENGTH * rate) as usize;
    let mut frames = vec![Vec::new(); total];
    // Half the cores, to leave the computer usable meanwhile.
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get() / 2)
        .max(1);
    std::thread::scope(|scope| {
        for chunk in frames.chunks_mut(total.div_ceil(threads)).enumerate() {
            let (page, opening, closing) = (&page, &opening, &closing);
            scope.spawn(move || {
                let first = chunk.0 * total.div_ceil(threads);
                for (i, frame) in chunk.1.iter_mut().enumerate() {
                    let now = (first + i) as f64 / rate;
                    let swoosh = if now < CLOSE_AT { opening } else { closing };
                    let mut press = Motion::resting(0.0);
                    for at in [OPEN_AT, CLOSE_AT] {
                        if now >= at - 0.09 {
                            press.go(at - 0.09, 1.0, Spring::new(0.12, 0.0));
                        }
                        if now >= at {
                            press.go(at, 0.0, Spring::lively());
                        }
                    }
                    let moment = if now < OPEN_AT { OPEN_AT } else { now };
                    *frame = draw(page, &swoosh.frame(moment), press.value(now));
                }
            });
        }
    });
    std::fs::write(file, frames.concat())
}
