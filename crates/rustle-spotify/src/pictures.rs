//! Pictures on their way from this PC to Spotify.

use std::io::Cursor;
use std::path::Path;

use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, Rgb, RgbImage, RgbaImage};

use crate::Cover;

/// Spotify shows no cover larger than this.
const SIDE: u32 = 640;
/// The listener's picture. Spotify's advice is more than 750, because less may look blurry.
pub const PORTRAIT_SIDE: u32 = 1000;
/// In bytes. Spotify's documents allow 256 KB for a playlist. For a person it could be far
/// more, but the listener is waiting.
const LARGEST_COVER: usize = 250_000;
const LARGEST_PORTRAIT: usize = 1_000_000;
const LARGEST_FILE: usize = 40 << 20;
const LONGEST_SIDE: u32 = 12_000;
/// What is kept of a picture that is still being cut. Spotify shows some 300 pixels of it.
const SHORT: f32 = 1280.0;
const LONG: f32 = 4096.0;

/// A picture as it is meant to be seen. Cameras only note down how they were held, so it is
/// turned here.
pub fn decode(file: &[u8]) -> Option<DynamicImage> {
    if file.len() > LARGEST_FILE {
        return None;
    }
    let reader = image::ImageReader::new(Cursor::new(file)).with_guessed_format().ok()?;
    if !matches!(reader.format(), Some(ImageFormat::Jpeg | ImageFormat::Png)) {
        let (wide, tall, pixels) = rustle_win::read_picture(file, LONGEST_SIDE)?;
        return RgbaImage::from_raw(wide, tall, pixels).map(Into::into);
    }
    let mut decoder = reader.into_decoder().ok()?;
    let turned = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(LONGEST_SIDE), Some(LONGEST_SIDE));
    decoder.set_limits(limits).ok()?;
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(turned);
    Some(picture)
}

fn cover(picture: RgbaImage) -> Cover {
    let (width, height) = picture.dimensions();
    Cover { width, height, rgba: picture.into_raw().into() }
}

/// Reads a picture file of this PC to choose a part of it. Takes a moment, so not for the
/// thread that draws.
pub fn read_picture(file: &Path) -> Option<Cover> {
    let picture = decode(&std::fs::read(file).ok()?)?;
    let (wide, tall) = (picture.width() as f32, picture.height() as f32);
    let scale = (SHORT / wide.min(tall)).min(LONG / wide.max(tall));
    if scale >= 1.0 {
        return Some(cover(picture.to_rgba8()));
    }
    let size = |side: f32| ((side * scale).round() as u32).max(1);
    Some(cover(picture.resize_exact(size(wide), size(tall), FilterType::Triangle).to_rgba8()))
}

impl Cover {
    /// A square part of the picture for the listener's profile. The place of its upper left
    /// corner and its side are in pixels.
    pub fn square(&self, left: f32, top: f32, side: f32) -> Option<Self> {
        let whole = RgbaImage::from_raw(self.width, self.height, self.rgba.to_vec())?;
        let side = (side.round() as u32).clamp(1, self.width.min(self.height).max(1));
        let place = |at: f32, long: u32| (at.max(0.0).round() as u32).min(long.saturating_sub(side));
        let part =
            image::imageops::crop_imm(&whole, place(left, self.width), place(top, self.height), side, side).to_image();
        Some(cover(image::imageops::resize(&part, PORTRAIT_SIDE, PORTRAIT_SIDE, FilterType::Lanczos3)))
    }

    /// The listener's picture as a file for Spotify.
    pub(crate) fn file(&self) -> Option<Vec<u8>> {
        file(&RgbaImage::from_raw(self.width, self.height, self.rgba.to_vec())?, LARGEST_PORTRAIT)
    }

    /// Turns the picture to the right by a quarter.
    pub fn turned(&self) -> Self {
        RgbaImage::from_raw(self.width, self.height, self.rgba.to_vec())
            .map_or_else(|| self.clone(), |picture| cover(image::imageops::rotate90(&picture)))
    }
}

/// The middle of a picture as a file for a playlist.
pub fn middle(picture: &DynamicImage) -> Option<Vec<u8>> {
    file(&picture.resize_to_fill(SIDE, SIDE, FilterType::Lanczos3).to_rgba8(), LARGEST_COVER)
}

/// A JPEG, which Spotify always takes. A detailed picture gets less quality, to stay small.
fn file(picture: &RgbaImage, largest: usize) -> Option<Vec<u8>> {
    // JPEG knows no transparency. Black fits the dark window.
    let solid = RgbImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [r, g, b, a] = picture.get_pixel(x, y).0;
        Rgb([r, g, b].map(|part| (u16::from(part) * u16::from(a) / 255) as u8))
    });
    [90, 80, 65, 45, 25].into_iter().find_map(|quality| {
        let mut file = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, quality).encode_image(&solid).ok()?;
        (file.len() <= largest).then_some(file)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn png(picture: &RgbaImage) -> Vec<u8> {
        let mut file = Cursor::new(Vec::new());
        picture.write_to(&mut file, ImageFormat::Png).unwrap();
        file.into_inner()
    }

    #[test]
    fn makes_a_square_file() {
        // Left half red, right half clear, and too wide.
        let wide = RgbaImage::from_fn(300, 100, |x, _| Rgba([255, 0, 0, if x < 150 { 255 } else { 0 }]));
        let file = middle(&decode(&png(&wide)).unwrap()).unwrap();
        assert!(file.starts_with(&[0xFF, 0xD8]), "a JPEG");
        let picture = image::load_from_memory(&file).unwrap().to_rgb8();
        assert_eq!(picture.dimensions(), (SIDE, SIDE));
        assert!(picture.get_pixel(100, 300)[0] > 240 && picture.get_pixel(540, 300)[0] < 15);
        assert!(decode(b"not a picture").is_none());
    }

    #[test]
    fn large_pictures_are_made_smaller_and_small_ones_stay() {
        let folder = std::env::temp_dir().join(format!("rustle-pictures-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let read = |wide: u32, tall: u32| {
            let path = folder.join("picture.png");
            std::fs::write(&path, png(&RgbaImage::from_pixel(wide, tall, Rgba([1, 2, 3, 255])))).unwrap();
            read_picture(&path).map(|cover| (cover.width, cover.height, cover.rgba.len()))
        };
        assert_eq!(read(30, 20), Some((30, 20, 2400)));
        assert_eq!(read(2560, 1920), Some((1707, 1280, 1707 * 1280 * 4)));
        assert_eq!(read(8000, 100), Some((4096, 51, 4096 * 51 * 4)));
        assert!(read_picture(&folder.join("nothing.png")).is_none());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn cuts_the_part_that_was_chosen() {
        // Every column has its own shade of red, every row of green.
        let whole = cover(RgbaImage::from_fn(200, 100, |x, y| Rgba([x as u8, y as u8, 0, 255])));
        let part = whole.square(150.0, 20.0, 40.0).unwrap();
        assert_eq!((part.width, part.height), (PORTRAIT_SIDE, PORTRAIT_SIDE));
        let point = |x: usize, y: usize| &part.rgba[4 * (y * PORTRAIT_SIDE as usize + x)..][..2];
        let near = |a: &[u8], b: [u8; 2]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1);
        assert!(near(point(6, 6), [150, 20]) && near(point(993, 993), [189, 59]));
        // Never outside of the picture, whatever is asked for.
        let corner = whole.square(190.0, -30.0, 900.0).unwrap();
        assert!(near(&corner.rgba[..2], [100, 0]));
        assert!(whole.square(f32::NAN, f32::NAN, f32::NAN).is_some());

        let turned = whole.turned();
        assert_eq!((turned.width, turned.height), (100, 200));
        assert_eq!(turned.rgba[..2], [0, 99], "the lower left corner is now the upper left one");
    }

    #[test]
    fn a_file_is_never_too_large() {
        // Nothing is harder to save than noise.
        let mut seed = 7_u32;
        let noise = RgbaImage::from_fn(PORTRAIT_SIDE, PORTRAIT_SIDE, |_, _| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let [a, b, c, _] = (seed >> 3).to_le_bytes();
            Rgba([a, b, c, 255])
        });
        assert!(cover(noise.clone()).file().unwrap().len() <= LARGEST_PORTRAIT);
        assert!(middle(&noise.into()).unwrap().len() <= LARGEST_COVER);
        assert!(file(&RgbaImage::from_pixel(9, 9, Rgba([9, 9, 9, 255])), LARGEST_COVER).is_some());
    }
}
