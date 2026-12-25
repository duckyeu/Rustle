//! The Rustle mark: three leaves bent by the wind, at the heights of a level meter.
//!
//! Drawn in code, so every size is sharp and there is no picture file to keep in
//! sync. Has no dependencies because the build script uses it for the program icon.

/// Samples per pixel along each side, for smooth edges.
const SAMPLES: u32 = 6;
/// Below this size the veins would only blur the leaves, and the leaves are drawn
/// larger so that they stay readable in the tray.
const SMALLEST_WITH_DETAIL: u32 = 40;
const SMALL_SCALE: f32 = 1.3;
/// The point that the enlarged leaves grow from.
const CENTER: (f32, f32) = (0.52, 0.49);

type Rgb = [f32; 3];

const TILE_TOP: Rgb = [0x34 as f32, 0x28 as f32, 0x22 as f32];
const TILE_BOTTOM: Rgb = [0x15 as f32, 0x10 as f32, 0x0E as f32];
/// A thin light edge, so the tile keeps its shape on a dark background.
const RIM: Rgb = [0x5A as f32, 0x48 as f32, 0x3E as f32];

/// Coordinates are fractions of the icon, with y pointing down.
struct Leaf {
    base: (f32, f32),
    tip: (f32, f32),
    /// Half the width at the widest point.
    width: f32,
    /// How far the wind pushes the middle sideways.
    bend: f32,
    dark: Rgb,
    light: Rgb,
}

const LEAVES: [Leaf; 3] = [
    Leaf {
        base: (0.335, 0.80),
        tip: (0.265, 0.44),
        width: 0.078,
        bend: -0.030,
        dark: [0x9C as f32, 0x3D as f32, 0x16 as f32],
        light: [0xD8 as f32, 0x6C as f32, 0x3F as f32],
    },
    Leaf {
        base: (0.475, 0.80),
        tip: (0.545, 0.17),
        width: 0.098,
        bend: -0.045,
        dark: [0xD0 as f32, 0x5F as f32, 0x33 as f32],
        light: [0xF8 as f32, 0x9C as f32, 0x70 as f32],
    },
    Leaf {
        base: (0.615, 0.80),
        tip: (0.795, 0.36),
        width: 0.082,
        bend: -0.045,
        dark: [0xEE as f32, 0x95 as f32, 0x65 as f32],
        light: [0xFF as f32, 0xCB as f32, 0xA6 as f32],
    },
];

impl Leaf {
    /// The color at a point, or `None` outside the leaf.
    fn color_at(&self, x: f32, y: f32, veins: bool) -> Option<Rgb> {
        let axis = (self.tip.0 - self.base.0, self.tip.1 - self.base.1);
        let length = axis.0.hypot(axis.1);
        let from_base = (x - self.base.0, y - self.base.1);
        let along = (from_base.0 * axis.0 + from_base.1 * axis.1) / (length * length);
        if !(0.0..=1.0).contains(&along) {
            return None;
        }
        let across = (from_base.1 * axis.0 - from_base.0 * axis.1) / length;
        let from_middle = across - self.bend * 4.0 * along * (1.0 - along);
        // Fullest below the middle, then tapering to a point.
        let half_width = self.width * (std::f32::consts::PI * along.powf(0.78)).sin();
        if from_middle.abs() > half_width {
            return None;
        }
        if veins && along < 0.80 && from_middle.abs() < 0.0075 * (1.0 - along / 0.80) + 0.0015 {
            return None;
        }
        Some(mix(self.dark, self.light, along))
    }
}

fn mix(a: Rgb, b: Rgb, amount: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * amount)
}

/// Distance from the edge of the tile, negative inside.
fn tile_distance(x: f32, y: f32) -> f32 {
    const MARGIN: f32 = 0.03;
    const RADIUS: f32 = 0.225;
    let reach = 0.5 - MARGIN - RADIUS;
    let dx = ((x - 0.5).abs() - reach).max(0.0);
    let dy = ((y - 0.5).abs() - reach).max(0.0);
    dx.hypot(dy) - RADIUS
}

/// Draws the mark as `size` x `size` RGBA pixels with straight alpha.
pub fn render(size: u32) -> Vec<u8> {
    let detailed = size >= SMALLEST_WITH_DETAIL;
    let scale = if detailed { 1.0 } else { SMALL_SCALE };
    let rim = (1.0 / size as f32).max(0.006);
    let step = 1.0 / (size * SAMPLES) as f32;
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for row in 0..size {
        for column in 0..size {
            let mut sum = [0.0f32; 3];
            let mut hits = 0u32;
            for sample in 0..SAMPLES * SAMPLES {
                let x = ((column * SAMPLES + sample % SAMPLES) as f32 + 0.5) * step;
                let y = ((row * SAMPLES + sample / SAMPLES) as f32 + 0.5) * step;
                let edge = tile_distance(x, y);
                if edge > 0.0 {
                    continue;
                }
                let leaf_x = CENTER.0 + (x - CENTER.0) / scale;
                let leaf_y = CENTER.1 + (y - CENTER.1) / scale;
                let color = LEAVES
                    .iter()
                    .rev()
                    .find_map(|leaf| leaf.color_at(leaf_x, leaf_y, detailed))
                    .unwrap_or_else(|| {
                        let tile = mix(TILE_TOP, TILE_BOTTOM, y);
                        // Brightest at the top, as if lit from above.
                        if edge > -rim {
                            mix(RIM, tile, y * 0.6)
                        } else {
                            tile
                        }
                    });
                hits += 1;
                for (total, channel) in sum.iter_mut().zip(color) {
                    *total += channel;
                }
            }
            let average = sum.map(|total| (total / hits.max(1) as f32).round() as u8);
            pixels.extend(average);
            pixels.push((hits * 255 / (SAMPLES * SAMPLES)) as u8);
        }
    }
    pixels
}

/// A Windows `.ico` file with one picture for each size, from 1 to 256 pixels.
pub fn ico(sizes: &[u32]) -> Vec<u8> {
    let pictures: Vec<(u32, Vec<u8>)> = sizes
        .iter()
        .map(|&size| (size, bitmap(size, &render(size))))
        .collect();
    let mut file = Vec::new();
    file.extend(0u16.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend((pictures.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * pictures.len();
    for (size, data) in &pictures {
        // The format stores 256 as 0.
        file.extend([(size % 256) as u8, (size % 256) as u8, 0, 0]);
        file.extend(1u16.to_le_bytes());
        file.extend(32u16.to_le_bytes());
        file.extend((data.len() as u32).to_le_bytes());
        file.extend((offset as u32).to_le_bytes());
        offset += data.len();
    }
    for (_, data) in pictures {
        file.extend(data);
    }
    file
}

/// The bitmap format used inside `.ico` files: rows from the bottom up, BGRA,
/// followed by a one-bit mask that stays empty because the alpha channel decides.
fn bitmap(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mask_bytes = size.div_ceil(32) * 4 * size;
    let mut data = Vec::with_capacity(40 + rgba.len() + mask_bytes as usize);
    data.extend(40u32.to_le_bytes());
    data.extend(size.to_le_bytes());
    data.extend((size * 2).to_le_bytes());
    data.extend(1u16.to_le_bytes());
    data.extend(32u16.to_le_bytes());
    data.extend([0; 24]);
    for row in rgba.chunks((size * 4) as usize).rev() {
        for &[r, g, b, a] in row.as_chunks::<4>().0 {
            data.extend([b, g, r, a]);
        }
    }
    data.resize(data.len() + mask_bytes as usize, 0);
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_a_rounded_tile_with_something_on_it() {
        for size in [16, 32, 64] {
            let pixels = render(size);
            assert_eq!(pixels.len(), (size * size * 4) as usize);
            assert_eq!(pixels[3], 0, "the corner must be see-through");
            let middle = ((size / 2 * size + size / 2) * 4) as usize;
            assert_eq!(pixels[middle + 3], 255);
            assert!(pixels[middle] > 150, "a leaf crosses the middle");
        }
    }

    #[test]
    fn icon_file_describes_its_contents() {
        let file = ico(&[16, 256]);
        let number = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(&file[..6], [0, 0, 1, 0, 2, 0]);
        assert_eq!((file[6], file[22]), (16, 0));
        let (first_len, first_at) = (number(14), number(18));
        let (second_len, second_at) = (number(30), number(34));
        assert_eq!(first_at, 6 + 2 * 16);
        assert_eq!(first_len, 40 + 16 * 16 * 4 + 16 * 4);
        assert_eq!(second_at, first_at + first_len);
        assert_eq!(file.len(), second_at + second_len);
        assert_eq!(number(second_at), 40);
    }
}
