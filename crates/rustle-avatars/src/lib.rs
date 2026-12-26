//! Ready-made pictures for the listener's account, drawn in code at any size.
//!
//! A figure only says how much of each tone there is at every point. The colors come last,
//! so that the interface can change them without drawing the figure again.

mod canvas;
mod figures;
mod shape;

use canvas::Canvas;
pub use figures::FIGURES;

pub type Rgb = [u8; 3];

/// How many tones a figure has, besides the ground behind it.
pub const TONES: usize = 4;

/// The colors of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub name: &'static str,
    /// Behind the figure, from the upper left to the lower right corner.
    pub ground: [Rgb; 2],
    /// One color for each tone of the figure.
    pub tones: [Rgb; TONES],
}

const fn rgb(hex: u32) -> Rgb {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
}

const fn mix(a: Rgb, b: Rgb, percent: u16) -> Rgb {
    const fn part(a: u8, b: u8, percent: u16) -> u8 {
        ((a as u16 * (100 - percent) + b as u16 * percent) / 100) as u8
    }
    [part(a[0], b[0], percent), part(a[1], b[1], percent), part(a[2], b[2], percent)]
}

const fn palette(name: &'static str, from: u32, to: u32, accent: u32) -> Palette {
    let (from, to) = (rgb(from), rgb(to));
    let light = mix(from, [255; 3], 90);
    let middle = mix(from, [255; 3], 46);
    let deep = mix(to, [8, 6, 10], 62);
    Palette { name, ground: [from, to], tones: [light, middle, deep, rgb(accent)] }
}

pub const PALETTES: [Palette; 10] = [
    palette("Copper", 0xE57F52, 0x8E3512, 0xFFD37A),
    palette("Rose", 0xE4738C, 0x8A2B50, 0xFFD27F),
    palette("Plum", 0xA06AC4, 0x452569, 0xFFB95E),
    palette("Indigo", 0x6A79E0, 0x272C74, 0xFFC25F),
    palette("Sky", 0x5AA9D6, 0x1D4F80, 0xFFCF6B),
    palette("Lagoon", 0x45AFA8, 0x14525A, 0xFFC76B),
    palette("Olive", 0x93A352, 0x3B4A1F, 0xFFD166),
    palette("Honey", 0xDBA040, 0x7E4A12, 0xFFF0B3),
    palette("Dusk", 0x8A7F92, 0x37303F, 0xFFB98A),
    palette("Night", 0x574E60, 0x1D1822, 0xF08A5D),
];

pub struct Figure {
    pub name: &'static str,
    /// The palette that suits it best, counted in [`PALETTES`].
    pub palette: usize,
    paint: fn(&mut Canvas),
}

impl Figure {
    /// Draws it as high and as wide as `size` pixels.
    pub fn draw(&self, size: usize) -> Drawing {
        let mut canvas = Canvas::new(size.max(1));
        (self.paint)(&mut canvas);
        canvas.0
    }
}

/// A figure without its colors.
#[derive(Debug, Clone)]
pub struct Drawing {
    pub size: usize,
    /// How much of each tone is in a pixel. What is missing to 1 is the ground.
    tones: Vec<[f32; TONES]>,
}

impl Drawing {
    /// How opaque each tone has to be painted, one over the other, to get this drawing.
    pub fn layers(&self) -> impl Iterator<Item = [u8; TONES]> + '_ {
        self.tones.iter().map(|tones| {
            let mut above = 0.0;
            let mut layers = [0; TONES];
            for (layer, tone) in layers.iter_mut().zip(tones).rev() {
                let left: f32 = 1.0 - above;
                let part = if left > 0.001 { tone / left } else { 0.0 };
                *layer = (part.clamp(0.0, 1.0) * 255.0).round() as u8;
                above += tone;
            }
            layers
        })
    }

    /// The whole picture as RGBA pixels, without transparency.
    pub fn colored(&self, palette: &Palette) -> Vec<u8> {
        let far = (2 * self.size.max(2) - 2) as f32;
        let mut pixels = Vec::with_capacity(self.tones.len() * 4);
        for (i, tones) in self.tones.iter().enumerate() {
            let along = (i % self.size + i / self.size) as f32 / far;
            let ground = 1.0 - tones.iter().sum::<f32>();
            let [from, to] = palette.ground;
            for k in 0..3 {
                let behind = f32::from(from[k]) + (f32::from(to[k]) - f32::from(from[k])) * along;
                let figure: f32 = tones.iter().zip(palette.tones).map(|(part, color)| part * f32::from(color[k])).sum();
                pixels.push((behind * ground + figure).round().clamp(0.0, 255.0) as u8);
            }
            pixels.push(255);
        }
        pixels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_figure_is_there_and_has_a_name_of_its_own() {
        for (i, figure) in FIGURES.iter().enumerate() {
            assert!(figure.palette < PALETTES.len(), "{}", figure.name);
            assert!(FIGURES[..i].iter().all(|other| other.name != figure.name));
            let drawing = figure.draw(48);
            assert_eq!(drawing.tones.len(), 48 * 48);
            let parts: Vec<f32> = drawing.tones.iter().map(|tones| tones.iter().sum()).collect();
            assert!(parts.iter().all(|part| (0.0..=1.001).contains(part)), "{}", figure.name);
            let covered = parts.iter().sum::<f32>() / parts.len() as f32;
            assert!((0.12..0.75).contains(&covered), "{} covers {covered}", figure.name);
        }
    }

    #[test]
    fn layers_give_the_same_picture_as_the_colors() {
        for (figure, palette) in FIGURES.iter().zip(PALETTES.iter().cycle()) {
            let drawing = figure.draw(40);
            let wanted = drawing.colored(palette);
            let far = 78.0;
            for (i, layers) in drawing.layers().enumerate() {
                let along = (i % 40 + i / 40) as f32 / far;
                for k in 0..3 {
                    let [from, to] = palette.ground.map(|color| f32::from(color[k]));
                    let mut shown = from + (to - from) * along;
                    for (opacity, color) in layers.into_iter().zip(palette.tones) {
                        shown += (f32::from(color[k]) - shown) * f32::from(opacity) / 255.0;
                    }
                    let off = (shown - f32::from(wanted[4 * i + k])).abs();
                    assert!(off < 3.0, "{} is off by {off} at {i}", figure.name);
                }
            }
        }
    }

    #[test]
    fn figures_stand_out_from_every_ground() {
        let light = |color: Rgb| color.iter().zip([0.30, 0.59, 0.11]).map(|(part, by)| f32::from(*part) * by).sum();
        for palette in PALETTES {
            let [from, to]: [f32; 2] = palette.ground.map(light);
            let [bright, middle, deep, accent]: [f32; TONES] = palette.tones.map(light);
            let ground = (from + to) / 2.0;
            assert!(bright - ground > 90.0 && middle - ground > 45.0, "{}", palette.name);
            assert!(ground - deep > 25.0 && accent - ground > 60.0, "{}", palette.name);
        }
    }

    #[test]
    fn draws_at_any_size() {
        for size in [0, 1, 2, 7, 640] {
            let drawing = FIGURES[0].draw(size);
            assert_eq!(drawing.size, size.max(1));
            assert_eq!(drawing.colored(&PALETTES[0]).len(), drawing.size * drawing.size * 4);
        }
        // The same figure at another size, and not a part of it.
        let covered = |size: usize| {
            let drawing = FIGURES[3].draw(size);
            drawing.tones.iter().map(|tones| tones.iter().sum::<f32>()).sum::<f32>() / (size * size) as f32
        };
        assert!((covered(24) - covered(200)).abs() < 0.01);
    }
}
