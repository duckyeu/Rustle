//! Rustle's ready-made pictures on screen. Each tone of a figure is a layer of its own, so
//! that its colors can glide.

use std::ops::Range;

use eframe::egui::epaint::RectShape;
use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, Id, Painter, Rect, TextureHandle, TextureOptions, Ui, Vec2, vec2,
};
use rustle_avatars::{FIGURES, PALETTES, Rgb, TONES};

use crate::anim::ease_out;
use crate::theme as t;

/// Some figures in one texture, tone by tone.
#[derive(Clone)]
pub struct Sheet {
    texture: TextureHandle,
    cells: usize,
    columns: usize,
}

impl Sheet {
    /// Draws figures that are `side` pixels wide. Takes a moment, so not for the thread that
    /// draws the window.
    pub fn new(ctx: &egui::Context, figures: Range<usize>, side: usize) -> Self {
        // The last cell is the second color of the ground, which all figures share.
        let cells = figures.len() * TONES + 1;
        let columns = (cells as f32).sqrt().ceil() as usize;
        let size = [columns * side, cells.div_ceil(columns) * side];
        let mut pixels = vec![Color32::TRANSPARENT; size[0] * size[1]];
        let mut put = |cell: usize, i: usize, opacity: u8| {
            let (x, y) = (cell % columns * side + i % side, cell / columns * side + i / side);
            pixels[y * size[0] + x] = Color32::from_white_alpha(opacity);
        };
        for (k, figure) in FIGURES[figures].iter().enumerate() {
            for (i, tones) in figure.draw(side).layers().enumerate() {
                for (tone, opacity) in tones.into_iter().enumerate() {
                    put(k * TONES + tone, i, opacity);
                }
            }
        }
        let far = (2 * side.max(2) - 2) as f32;
        for i in 0..side * side {
            put(cells - 1, i, ((i % side + i / side) as f32 / far * 255.0) as u8);
        }
        let texture = ctx.load_texture("figures", ColorImage::new(size, pixels), TextureOptions::LINEAR);
        Self { texture, cells, columns }
    }

    /// Where a cell is in the texture. Half a pixel less on each side, so that nothing of its
    /// neighbours shows.
    fn place(&self, cell: usize) -> Rect {
        let size = self.texture.resolution_vec2();
        let side = size.x / self.columns as f32;
        let at = vec2((cell % self.columns) as f32, (cell / self.columns) as f32) * side;
        let (from, to) = (at + Vec2::splat(0.5), at + Vec2::splat(side - 0.5));
        Rect::from_min_max((from / size).to_pos2(), (to / size).to_pos2())
    }

    /// Paints one of its figures as a round picture.
    pub fn paint(&self, p: &Painter, rect: Rect, which: usize, Colors(colors): Colors) {
        let radius = rect.width() / 2.0;
        p.circle_filled(rect.center(), radius, colors[0]);
        let cells = [self.cells - 1].into_iter().chain((0..TONES).map(|tone| which * TONES + tone));
        for (cell, color) in cells.zip(&colors[1..]) {
            let shape = RectShape::filled(rect, CornerRadius::same(radius.min(255.0) as u8), *color);
            p.add(shape.with_texture(self.texture.id(), self.place(cell)));
        }
    }
}

/// What a figure is painted with: two colors for the ground, and one for each tone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors([Color32; 2 + TONES]);

impl Colors {
    pub fn of(palette: usize) -> Self {
        let palette = &PALETTES[palette];
        let color = |[r, g, b]: Rgb| Color32::from_rgb(r, g, b);
        Self(std::array::from_fn(|i| color(if i < 2 { palette.ground[i] } else { palette.tones[i - 2] })))
    }

    fn toward(self, other: Self, part: f32) -> Self {
        Self(std::array::from_fn(|i| t::mix(self.0[i], other.0[i], part)))
    }

    /// The color that stands for all of them.
    pub fn ground(self) -> Color32 {
        t::mix(self.0[0], self.0[1], 0.3)
    }
}

/// The colors of a figure at this moment. They take `delay` seconds to notice that another
/// palette was chosen, so that a change runs over all figures like a wave.
pub fn glide(ui: &Ui, figure: usize, palette: usize, delay: f32, reduced: bool) -> Colors {
    const LASTS: f32 = 0.32;
    let (id, time) = (Id::unique(("figure colors", figure)), ui.input(|input| input.time));
    let wanted = Colors::of(palette);
    let part = |since: f64| ease_out((((time - since) as f32 - delay) / LASTS).clamp(0.0, 1.0));
    let kept = ui.data(|data| data.get_temp::<(Colors, usize, f64)>(id)).filter(|_| !reduced);
    let (mut from, before, mut since) = kept.unwrap_or((wanted, palette, f64::NEG_INFINITY));
    if before != palette {
        // It sets off from wherever it is, even on the way to another palette.
        (from, since) = (from.toward(Colors::of(before), part(since)), time);
    }
    ui.data_mut(|data| data.insert_temp(id, (from, palette, since)));
    if time - since < f64::from(delay + LASTS) {
        ui.ctx().request_repaint();
    }
    from.toward(wanted, part(since))
}
