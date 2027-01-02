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

const ICON: u16 = 3;
const ICON_GROUP: u16 = 14;

/// The mark as a compiled Windows resource (`.res`), with one picture for each size, from 1 to
/// 256 pixels. The linker puts it into the program, where Windows takes the icon for the file,
/// for shortcuts and for the taskbar once Rustle is pinned. The icon of a window is not enough:
/// it only exists while the window does.
pub fn resource(sizes: &[u32]) -> Vec<u8> {
    // An empty entry comes first. It tells this format from the one of 16-bit Windows.
    let mut file = entry(0, 0, &[]);
    let mut group = Vec::new();
    group.extend(0u16.to_le_bytes());
    group.extend(1u16.to_le_bytes());
    group.extend((sizes.len() as u16).to_le_bytes());
    for (id, &size) in (1u16..).zip(sizes) {
        let picture = bitmap(size, &render(size));
        // The format stores 256 as 0.
        group.extend([(size % 256) as u8, (size % 256) as u8, 0, 0]);
        group.extend(1u16.to_le_bytes());
        group.extend(32u16.to_le_bytes());
        group.extend((picture.len() as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
        file.extend(entry(ICON, id, &picture));
    }
    file.extend(entry(ICON_GROUP, 1, &group));
    file
}

/// One resource: a header of 32 bytes, then the data, filled up to a multiple of four.
fn entry(kind: u16, id: u16, data: &[u8]) -> Vec<u8> {
    let mut entry = Vec::with_capacity(32 + data.len() + 3);
    entry.extend((data.len() as u32).to_le_bytes());
    entry.extend(32u32.to_le_bytes());
    // 0xFFFF says that a number follows instead of a name.
    for number in [0xFFFF, kind, 0xFFFF, id] {
        entry.extend(number.to_le_bytes());
    }
    // Versions, flags and language stay empty: the icon is the same everywhere.
    entry.extend([0; 16]);
    entry.extend(data);
    entry.resize(entry.len().next_multiple_of(4), 0);
    entry
}

/// The bitmap format used for icons: rows from the bottom up, BGRA,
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
    fn resource_describes_its_contents() {
        let file = resource(&[17, 256]);
        let short = |at: usize| u16::from_le_bytes(file[at..at + 2].try_into().unwrap());
        let number = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        let mut entries = Vec::new();
        let mut at = 0;
        while at < file.len() {
            assert_eq!(number(at + 4), 32);
            assert_eq!((short(at + 8), short(at + 12)), (0xFFFF, 0xFFFF));
            entries.push((short(at + 10), short(at + 14), at + 32, number(at)));
            at += 32 + number(at).next_multiple_of(4);
        }
        let [empty, small, large, group] = entries[..] else {
            panic!("four entries, not {}", entries.len())
        };
        assert_eq!((empty.0, empty.1, empty.3), (0, 0, 0));
        assert_eq!((small.0, small.1), (ICON, 1));
        assert_eq!(small.3, 40 + 17 * 17 * 4 + 17 * 4);
        assert_eq!((large.0, large.1), (ICON, 2));
        assert_eq!((group.0, group.1, group.3), (ICON_GROUP, 1, 6 + 2 * 14));
        assert_eq!(
            file[group.2..group.2 + 8],
            [0, 0, 1, 0, 2, 0, 17, 17],
            "two icons, the first with 17 pixels"
        );
        assert_eq!(file[group.2 + 20], 0, "256 is stored as 0");
        for (at, picture) in [(group.2 + 6, small), (group.2 + 20, large)] {
            assert_eq!(number(at + 8), picture.3);
            assert_eq!(short(at + 12), picture.1);
            assert_eq!(number(picture.2), 40, "a picture begins with its header");
        }
    }
}
