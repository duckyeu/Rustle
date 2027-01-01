//! Covers that fly: from a card to the page it opens, and from a song to the queue. The
//! picture of the listener travels between its places as well.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, Id, LayerId, Order, Painter, Pos2, Rect, Ui, UiBuilder, Vec2, pos2, vec2,
};
use rustle_core::Image;
use rustle_spotify::Source;

use crate::anim::{self, ease_out};
use crate::app::{App, CoverState, picture};
use crate::theme as t;

const LANDING: f64 = 0.42;
const TO_QUEUE: f64 = 0.62;

/// What is known about a page before it has loaded, because its card was there.
#[derive(Clone)]
pub struct Departure {
    source: Source,
    pub name: String,
    pub images: Arc<[Image]>,
    from: Rect,
    radius: f32,
    at: f64,
}

fn above(ui: &Ui) -> Painter {
    ui.ctx().layer_painter(LayerId::new(Order::Foreground, Id::unique("flight")))
}

/// The same place for what needs more than a painter.
pub fn sky(ui: &mut Ui) -> Ui {
    let layer = LayerId::new(Order::Foreground, Id::unique("flight"));
    let mut sky = ui.new_child(UiBuilder::new().layer_id(layer).max_rect(ui.max_rect()));
    sky.set_clip_rect(ui.ctx().content_rect());
    sky.set_opacity(1.0);
    sky
}

/// Draws a cover if it has arrived, and says whether it has.
pub fn paint(app: &App, p: &Painter, rect: Rect, radius: f32, images: &[Image], opacity: f32) -> bool {
    // Any size will do while it moves.
    let mut sizes = [rect.width() * p.pixels_per_point(), 0.0, 9999.0].into_iter();
    let ready = sizes.find_map(|size| match app.covers.get(&picture(images, size)?) {
        Some(CoverState::Ready(art, ..)) => Some(art),
        _ => None,
    });
    let Some(art) = ready else { return false };
    let scale = rect.width() / art.size().max_elem();
    let texture = art.at(scale * p.pixels_per_point());
    let fitted = Rect::from_center_size(rect.center(), art.size() * scale);
    let color = Color32::WHITE.gamma_multiply(opacity);
    let shape = egui::epaint::RectShape::filled(fitted, CornerRadius::same(radius as u8), color);
    p.add(shape.with_texture(texture.id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))));
    true
}

/// A page was chosen by its card, whose cover is at `from`.
pub fn depart(ui: &Ui, source: &Source, name: &str, images: &Arc<[Image]>, from: Rect, radius: f32) {
    let at = ui.input(|input| input.time);
    let departure = Departure { source: source.clone(), name: name.into(), images: images.clone(), from, radius, at };
    ui.data_mut(|data| data.insert_temp(Id::unique("departure"), departure));
}

/// What was on the card that led to this page, if one did.
pub fn departed(ui: &Ui, source: &Source) -> Option<Departure> {
    ui.data(|data| data.get_temp::<Departure>(Id::unique("departure"))).filter(|it| it.source == *source)
}

/// Draws the cover on its way from the card to its place on the page. Returns whether it is
/// still in the air.
pub fn land(app: &App, ui: &Ui, departure: &Departure, to: Rect) -> bool {
    let part = ((ui.input(|input| input.time) - departure.at) / LANDING) as f32;
    if part >= 1.0 || app.reduced {
        return false;
    }
    let part = ease_out(part);
    let from = departure.from;
    let middle = from.center().lerp(to.center(), part);
    let size = egui::lerp(from.width()..=to.width(), part);
    let radius = egui::lerp(departure.radius..=8.0, part);
    let rect = Rect::from_center_size(middle, Vec2::splat(size));
    let p = above(ui);
    let lifted = (part * std::f32::consts::PI).sin();
    anim::glow(&p, middle + vec2(0.0, 14.0), size * 0.9, Color32::from_black_alpha(130).gamma_multiply(lifted));
    let is_drawn = paint(app, &p, rect, radius, &departure.images, 1.0);
    ui.ctx().request_repaint();
    is_drawn
}

/// How many seconds the listener's picture is on its way.
const FACE_LANDING: f64 = 0.5;

/// The listener's picture on its way.
#[derive(Clone, Copy)]
struct Trip {
    from: Rect,
    at: f64,
    /// Where it was drawn last.
    now: Rect,
}

/// Where the listener's picture is, if it is in the air.
pub fn face_in_air(ctx: &egui::Context) -> Option<Rect> {
    let time = ctx.input(|input| input.time);
    let trip = ctx.data(|data| data.get_temp::<Trip>(Id::unique("face")))?;
    (time - trip.at < FACE_LANDING).then_some(trip.now)
}

/// The listener's picture sets off from here, to wherever it is shown next. If it is in the
/// air already, it turns around right there.
pub fn send_face(ctx: &egui::Context, from: Rect) {
    let from = face_in_air(ctx).unwrap_or(from);
    let at = ctx.input(|input| input.time);
    ctx.data_mut(|data| data.insert_temp(Id::unique("face"), Trip { from, at, now: from }));
}

/// Where the listener's picture is on its way to this place. `None` once it has landed.
pub fn face(app: &App, ui: &Ui, to: Rect) -> Option<Rect> {
    let id = Id::unique("face");
    let Trip { from, at, .. } = ui.data(|data| data.get_temp(id))?;
    let part = ((ui.input(|input| input.time) - at) / FACE_LANDING) as f32;
    // It would fly in front of the window for choosing another one.
    if part >= 1.0 || app.reduced || app.chooser.is_some() {
        ui.data_mut(|data| data.remove::<Trip>(id));
        return None;
    }
    ui.ctx().request_repaint();
    let part = ease_out(part);
    let lifted = 34.0 * (part * std::f32::consts::PI).sin();
    let middle = from.center().lerp(to.center(), part) - vec2(0.0, lifted);
    let now = Rect::from_center_size(middle, Vec2::splat(egui::lerp(from.width()..=to.width(), part)));
    ui.data_mut(|data| data.insert_temp(id, Trip { from, at, now }));
    Some(now)
}

#[derive(Clone)]
struct Flying {
    images: Arc<[Image]>,
    from: Pos2,
    at: f64,
}

type Sky = Vec<Flying>;

/// A song was put into the queue: its cover sets off from the pointer.
pub fn to_queue(ui: &Ui, images: &Arc<[Image]>) {
    let Some(from) = ui.input(|input| input.pointer.latest_pos()) else { return };
    let flying = Flying { images: images.clone(), from, at: ui.input(|input| input.time) };
    ui.data_mut(|data| data.get_temp_mut_or_default::<Sky>(Id::unique("sky")).push(flying));
}

/// Draws everything that flies to the queue, whose button is at `to`.
pub fn draw(app: &App, ui: &Ui, to: Pos2) {
    let id = Id::unique("sky");
    let Some(mut sky) = ui.data(|data| data.get_temp::<Sky>(id)).filter(|sky| !sky.is_empty()) else { return };
    let time = ui.input(|input| input.time);
    let p = above(ui);
    for flying in &sky {
        let part = ((time - flying.at) / TO_QUEUE) as f32;
        if part < 1.0 {
            // Slowly up first, and then faster and faster down to the button.
            let part = part * part * (2.0 - part);
            let peak = pos2(egui::lerp(flying.from.x..=to.x, 0.4), flying.from.y.min(to.y) - 130.0);
            let at = flying.from.lerp(peak, part).lerp(peak.lerp(to, part), part);
            let size = egui::lerp(54.0..=18.0, part);
            let opacity = ((1.0 - part) / 0.12).min(1.0);
            let rect = Rect::from_center_size(at, Vec2::splat(size));
            anim::glow(&p, at, size * 1.1, t::COPPER.gamma_multiply(0.35 * opacity));
            if !paint(app, &p, rect, 6.0, &flying.images, opacity) {
                t::leaf(&p, at, size * 1.2, 0.4 + 2.0 * part, [t::COPPER, t::APRICOT], opacity);
            }
        } else {
            let part = ((part - 1.0) * 1.6).min(1.0);
            let ring = egui::Stroke::new(2.5 * (1.0 - part), t::COPPER.gamma_multiply(1.0 - part));
            p.circle_stroke(to, 10.0 + 18.0 * ease_out(part), ring);
        }
    }
    sky.retain(|flying| time - flying.at < TO_QUEUE * 1.65);
    ui.data_mut(|data| data.insert_temp(id, sky));
    ui.ctx().request_repaint();
}
