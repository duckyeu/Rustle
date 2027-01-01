//! Pictures as textures. A large one that is drawn at the size of an icon shows one point
//! out of many and looks torn, so there are smaller copies of it for that.

use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions, Vec2};

/// The longer side of the smallest copy. Covers in lists and faces in corners need no more.
const SMALL: usize = 64;

#[derive(Clone)]
pub struct Art {
    whole: TextureHandle,
    /// The smallest first.
    copies: Vec<TextureHandle>,
}

impl Art {
    /// With one small copy. That is quick, because covers arrive while the window is busy.
    pub fn new(ctx: &Context, name: &str, picture: ColorImage) -> Self {
        let copy = (longest(&picture) >= 2 * SMALL).then(|| shrunk(&picture, SMALL, 4));
        Self::load(ctx, name, picture, copy.into_iter().collect())
    }

    /// With copies of every size. Takes a moment, so not for the thread that draws.
    pub fn with_all_sizes(ctx: &Context, name: &str, picture: ColorImage) -> Self {
        let mut copies: Vec<ColorImage> = Vec::new();
        loop {
            let last = copies.last().unwrap_or(&picture);
            let half = longest(last) / 2;
            if half < SMALL {
                break;
            }
            copies.push(shrunk(last, half, 2));
        }
        copies.reverse();
        Self::load(ctx, name, picture, copies)
    }

    fn load(ctx: &Context, name: &str, picture: ColorImage, copies: Vec<ColorImage>) -> Self {
        let load = |picture| ctx.load_texture(name, picture, TextureOptions::LINEAR);
        Self { copies: copies.into_iter().map(load).collect(), whole: load(picture) }
    }

    /// In pixels, as the picture came.
    pub fn size(&self) -> Vec2 {
        self.whole.resolution_vec2()
    }

    /// What to draw where one pixel of the picture takes up `scale` pixels on screen.
    pub fn at(&self, scale: f32) -> &TextureHandle {
        // Nobody sees when a copy is stretched a little.
        let needed = 0.75 * scale * self.size().max_elem();
        self.copies.iter().find(|copy| copy.resolution_vec2().max_elem() >= needed).unwrap_or(&self.whole)
    }
}

fn longest(picture: &ColorImage) -> usize {
    picture.width().max(picture.height())
}

/// A copy with a longer side of `side`. Every pixel is the average of `points` by `points`
/// ones, evenly spread over the part that it stands for.
fn shrunk(picture: &ColorImage, side: usize, points: usize) -> ColorImage {
    let size = picture.resolution().map(|long| (long * side / longest(picture)).max(1));
    let places = |axis: usize| -> Vec<usize> {
        let count = points * size[axis];
        (0..count).map(|i| (2 * i + 1) * picture.resolution()[axis] / (2 * count)).collect()
    };
    let (columns, rows) = (places(0), places(1));
    let mut pixels = Vec::with_capacity(size[0] * size[1]);
    for rows in rows.chunks_exact(points) {
        for columns in columns.chunks_exact(points) {
            let mut sum = [0; 4];
            for row in rows {
                for column in columns {
                    let color = picture.pixels()[row * picture.width() + column].to_array();
                    (0..4).for_each(|i| sum[i] += usize::from(color[i]));
                }
            }
            let all = points * points;
            let [r, g, b, a] = sum.map(|sum| ((sum + all / 2) / all) as u8);
            pixels.push(Color32::from_rgba_premultiplied(r, g, b, a));
        }
    }
    ColorImage::new(size, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stripes(wide: usize, tall: usize) -> ColorImage {
        let color = |i: usize| if (i % wide).is_multiple_of(2) { Color32::WHITE } else { Color32::BLACK };
        ColorImage::new([wide, tall], (0..wide * tall).map(color).collect())
    }

    #[test]
    fn fine_stripes_become_gray() {
        for (points, side) in [(4, SMALL), (2, 160)] {
            let copy = shrunk(&stripes(320, 160), side, points);
            assert_eq!(copy.resolution(), [side, side / 2]);
            assert!(copy.pixels().iter().all(|pixel| pixel.r().abs_diff(128) <= 32 && pixel.a() == 255), "{points}");
        }
        let line = shrunk(&stripes(4000, 3), SMALL, 4);
        assert_eq!(line.resolution(), [SMALL, 1]);
    }

    #[test]
    fn the_copy_fits_the_place() {
        let ctx = Context::default();
        let sizes = |art: &Art, on_screen: &[f32]| -> Vec<f32> {
            let scale = |pixels: &f32| pixels / art.size().max_elem();
            on_screen.iter().map(|pixels| art.at(scale(pixels)).resolution_vec2().max_elem()).collect()
        };
        let cover = Art::new(&ctx, "cover", stripes(300, 300));
        assert_eq!(sizes(&cover, &[26.0, 64.0, 80.0, 90.0, 900.0]), [64.0, 64.0, 64.0, 300.0, 300.0]);
        assert_eq!(sizes(&Art::new(&ctx, "small", stripes(100, 100)), &[20.0]), [100.0]);
        let photo = Art::with_all_sizes(&ctx, "photo", stripes(1000, 600));
        assert_eq!(sizes(&photo, &[20.0, 125.0, 240.0, 500.0, 700.0]), [125.0, 125.0, 250.0, 500.0, 1000.0]);
        assert_eq!(photo.size(), Vec2::new(1000.0, 600.0));
    }
}
