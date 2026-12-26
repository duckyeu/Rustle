//! The tiles for moods on Discover. Each one has a little scene of its own, which moves
//! slowly and wakes up under the pointer.

use std::f32::consts::{PI, TAU};

use eframe::egui::{
    self, Align2, Color32, Id, Painter, Pos2, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use rustle_spotify::Source;

use crate::anim::{self, arrive};
use crate::app::{Action, App, View};
use crate::theme::{self as t, bold, line};
use crate::ui::{Actions, layer};

const TALL: f32 = 86.0;
const GAP: f32 = 12.0;
const RADIUS: f32 = 13.0;

#[derive(Clone, Copy)]
enum Scene {
    Waves,
    Rings,
    Confetti,
    Pulse,
    Rain,
    Road,
    Strings,
    Bars,
    Vinyl,
    Keys,
    Sun,
    Night,
}

/// A name, the words Rustle searches for, the colors from left to right, and the scene.
type Mood = (&'static str, &'static str, [u32; 2], Scene);

const MOODS: [Mood; 12] = [
    ("Chill", "chill", [0x1F4E5F, 0x3C8D93], Scene::Waves),
    ("Focus", "focus instrumental", [0x3A2F5B, 0x6C58A8], Scene::Rings),
    ("Party", "party hits", [0x8A2255, 0xD1497A], Scene::Confetti),
    ("Workout", "workout", [0x8C2F16, 0xD9622B], Scene::Pulse),
    ("Rainy day", "rainy day", [0x2B3B52, 0x55718F], Scene::Rain),
    ("Road trip", "road trip", [0x8A4A1E, 0xDB8E3F], Scene::Road),
    ("Acoustic", "acoustic", [0x5B4022, 0x9C7139], Scene::Strings),
    ("Electronic", "electronic", [0x20335F, 0x3E62B8], Scene::Bars),
    ("Hip-hop", "hip hop", [0x5A1F2B, 0xA33E48], Scene::Vinyl),
    ("Jazz", "jazz", [0x3F2B1D, 0x86582F], Scene::Keys),
    ("Indie", "indie", [0x3D5229, 0x7F9445], Scene::Sun),
    ("Late night", "late night", [0x191B3A, 0x3E3A78], Scene::Night),
];

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Returns how much room the tiles take.
pub fn tiles(app: &App, ui: &mut Ui, place: Rect, out: &mut Actions) -> f32 {
    let columns = match place.width() {
        wide if wide >= 1020.0 => 6,
        wide if wide >= 680.0 => 4,
        wide if wide >= 460.0 => 3,
        _ => 2,
    };
    let wide = (place.width() + GAP) / columns as f32;
    for (i, mood) in MOODS.iter().enumerate() {
        let at = place.min + vec2((i % columns) as f32 * wide, (i / columns) as f32 * (TALL + GAP));
        let tile = Rect::from_min_size(at, vec2(wide - GAP, TALL));
        if ui.is_rect_visible(tile.expand(8.0)) {
            let come = arrive(ui, app.view_at, 0.08 + 0.025 * i as f32, app.reduced);
            let ui = &mut layer(ui, ("mood", i), come);
            draw(app, ui, tile.translate(vec2(0.0, 20.0 * (1.0 - come))), mood, out);
        }
    }
    MOODS.len().div_ceil(columns) as f32 * (TALL + GAP)
}

fn draw(app: &App, ui: &mut Ui, tile: Rect, &(name, words, colors, scene): &Mood, out: &mut Actions) {
    let response = ui.interact(tile, ui.scope_id().with("mood"), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered() || response.has_focus());
    let down = if response.is_pointer_button_down_on() { 2.0 } else { 0.0 };
    let tile = tile.translate(vec2(0.0, down - 3.0 * lit));
    let [dark, light] = colors.map(rgb);
    let light = t::mix(light, Color32::WHITE, 0.08 * lit);
    if lit > 0.01 {
        let below = tile.center() + vec2(0.0, 12.0);
        anim::glow(ui.painter(), below, tile.width() * 0.62, light.gamma_multiply(0.35 * lit));
    }
    anim::across(ui.painter(), tile, RADIUS, [dark, light]);
    let time = if app.reduced { 2.0 } else { own_time(ui, response.id, lit) };
    let clip = tile.intersect(ui.clip_rect());
    play(&ui.painter().with_clip_rect(clip), tile, scene, [dark, light], time);
    let at = tile.left_top() + vec2(16.0, 24.0);
    line(ui.painter(), at, Align2::LEFT_CENTER, name, bold(16.5), t::TEXT, tile.width() - 30.0);
    if response.has_focus() {
        ui.painter().rect_stroke(tile, RADIUS, Stroke::new(2.0, t::TEXT), StrokeKind::Inside);
    }
    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        out.push(Action::Open(View::Page(Source::Search(words.into()))));
    }
}

/// Seconds in the scene, which pass faster under the pointer. Added up step by step, so that
/// nothing jumps when the speed changes.
fn own_time(ui: &Ui, id: Id, lit: f32) -> f32 {
    let step = ui.input(|input| input.stable_dt).min(0.1) * (0.35 + 1.4 * lit);
    if lit > 0.01 {
        ui.ctx().request_repaint();
    }
    ui.data_mut(|data| {
        let time = data.get_temp_mut_or_insert_with(id.with("time"), || 2.0_f32);
        *time += step;
        *time
    })
}

/// Always the same number from 0 to 1 for the same input.
fn chance(i: usize, salt: f32) -> f32 {
    ((i as f32 * 12.9898 + salt * 78.233).sin() * 43_758.547).fract().abs()
}

/// Draws at the right side. Whatever touches the edge has to follow its round corners.
fn play(p: &Painter, tile: Rect, scene: Scene, [dark, light]: [Color32; 2], time: f32) {
    let bright = |strength: f32| Color32::WHITE.gamma_multiply(strength);
    let center = pos2(tile.right() - 46.0, tile.center().y + 4.0);
    // Scenes begin where the name ends.
    let room = (tile.width() - 112.0).clamp(70.0, 150.0);
    let left = tile.right() - room;
    match scene {
        Scene::Waves => {
            for (i, strength) in [0.10, 0.12, 0.16].into_iter().enumerate() {
                let i = i as f32;
                let top =
                    move |x: f32| 0.60 + 0.13 * i + 0.07 * (x * (5.0 + i) + time * (0.9 - 0.2 * i) + i * 2.0).sin();
                anim::under(p, tile, RADIUS, top, bright(strength));
            }
        }
        Scene::Rings => {
            for i in 0..4 {
                let part = (time * 0.16 + i as f32 / 4.0).fract();
                let strength = 0.55 * (part * PI).sin();
                p.circle_stroke(center, 4.0 + 32.0 * part, Stroke::new(1.8, bright(strength)));
            }
            p.circle_filled(center, 5.0, bright(0.9));
        }
        Scene::Confetti => {
            const COLORS: [Color32; 4] = [t::APRICOT, Color32::WHITE, rgb(0x7FD8E8), rgb(0xFFD86B)];
            for i in 0..18 {
                let part = (time * (0.10 + 0.08 * chance(i, 1.0)) + chance(i, 2.0)).fract();
                let sway = 5.0 * (time * 1.6 + i as f32).sin();
                let at = pos2(left + (room - 16.0) * chance(i, 3.0) + sway, tile.top() + 4.0 + (TALL - 8.0) * part);
                let turn = egui::emath::Rot2::from_angle(time * 1.8 + i as f32);
                let corner = |x: f32, y: f32| at + turn * vec2(x, y);
                let paper = vec![corner(-3.2, -1.9), corner(3.2, -1.9), corner(3.2, 1.9), corner(-3.2, 1.9)];
                let color = COLORS[i % 4].gamma_multiply(0.9 * (part * PI).sin());
                p.add(Shape::convex_polygon(paper, color, Stroke::NONE));
            }
        }
        Scene::Pulse => {
            // A heartbeat, with a bright dot that draws it.
            let beat = |x: f32| {
                let x = (x * 2.0).fract();
                let peak = |at: f32, wide: f32| (-((x - at) / wide).powi(2)).exp();
                0.18 * peak(0.25, 0.05) - 0.22 * peak(0.42, 0.018) + peak(0.48, 0.022) - 0.36 * peak(0.54, 0.02)
                    + 0.24 * peak(0.75, 0.06)
            };
            let head = (time * 0.32).fract();
            let at = |x: f32| pos2(left + (room - 16.0) * x, center.y + 8.0 - 32.0 * beat(x));
            for i in 0..90 {
                let (x, next) = (i as f32 / 90.0, (i + 1) as f32 / 90.0);
                let behind = (head - x).rem_euclid(1.0);
                p.line_segment([at(x), at(next)], Stroke::new(2.2, bright(0.12 + 0.75 * (1.0 - behind).powi(3))));
            }
            p.circle_filled(at(head), 3.4, Color32::WHITE);
        }
        Scene::Rain => {
            let cloud = pos2(center.x - 14.0, tile.top() + 27.0);
            for i in 0..14 {
                let part = (time * (0.55 + 0.25 * chance(i, 1.0)) + chance(i, 2.0)).fract();
                let x = cloud.x - 34.0 + 68.0 * chance(i, 3.0);
                let at = pos2(x - 7.0 * part, cloud.y + 8.0 + 44.0 * part);
                p.line_segment([at, at + vec2(-1.6, 8.0)], Stroke::new(1.6, bright(0.65 * (part * PI).sin())));
            }
            let color = t::mix(light, Color32::WHITE, 0.55);
            for (x, y, size) in [(-24.0, 3.0, 12.0), (-6.0, -5.0, 17.0), (15.0, 0.0, 14.0), (30.0, 5.0, 9.0)] {
                p.circle_filled(cloud + vec2(x, y), size, color);
            }
            p.rect_filled(Rect::from_min_max(cloud + vec2(-26.0, 2.0), cloud + vec2(32.0, 14.4)), 6.0, color);
        }
        Scene::Road => {
            let sun = pos2(center.x - 8.0, tile.top() + 34.0);
            anim::glow(p, sun, 46.0, bright(0.22));
            p.circle_filled(sun, 15.0, rgb(0xFFE3A8));
            for (i, amount) in [0.35, 0.75].into_iter().enumerate() {
                let i = i as f32;
                let drift = time * (0.10 + 0.16 * i);
                let top = move |x: f32| 0.56 + 0.17 * i + 0.09 * (x * (6.0 + 3.0 * i) + drift + i).sin();
                anim::under(p, tile, RADIUS, top, t::mix(light, dark, amount));
            }
            let y = tile.bottom() - 9.0;
            for i in 0..8 {
                let part = ((i as f32 / 8.0) - time * 0.09).rem_euclid(1.0);
                let x = tile.left() + 16.0 + (tile.width() - 44.0) * part;
                let color = bright(0.7 * (part * PI).sin());
                p.line_segment([pos2(x, y), pos2(x + 11.0, y)], Stroke::new(2.0, color));
            }
        }
        Scene::Strings => {
            p.circle_filled(center, 27.0, dark.gamma_multiply(0.75));
            p.circle_stroke(center, 30.0, Stroke::new(1.6, bright(0.30)));
            for i in 0..5 {
                let y = center.y - 16.0 + 8.0 * i as f32;
                // One string after the other is plucked and calms down again.
                let since = (time * 0.7 - i as f32 * 0.16).rem_euclid(1.6);
                let swing = 3.6 * (-3.2 * since).exp() * (since * 60.0).sin();
                let point = |k: usize| {
                    let x = k as f32 / 24.0;
                    pos2(left + (room - 2.0) * x, y + swing * (x * PI).sin())
                };
                let color = bright(0.40 + 0.35 * (-2.0 * since).exp());
                p.add(Shape::line((0..=24).map(point).collect(), Stroke::new(1.0 + 0.25 * i as f32, color)));
            }
        }
        Scene::Bars => {
            let count = ((room - 16.0) / 13.0) as usize;
            for i in 0..count {
                let x = tile.right() - 24.0 - 13.0 * i as f32;
                let wave = (time * 2.1 + i as f32 * 0.9).sin() * (time * 1.3 + i as f32 * 1.7).cos();
                let high = (3.0 + 2.6 * wave).round() as usize;
                for k in 0..6 {
                    let block = Rect::from_min_size(pos2(x, tile.bottom() - 18.0 - 9.0 * k as f32), vec2(9.0, 6.0));
                    p.rect_filled(block, 1.5, bright(if k <= high { 0.30 + 0.11 * k as f32 } else { 0.07 }));
                }
            }
        }
        Scene::Vinyl => {
            p.circle_filled(center, 34.0, rgb(0x17100F));
            for radius in [29.0, 25.0, 21.0, 17.0] {
                p.circle_stroke(center, radius, Stroke::new(1.0, bright(0.10)));
            }
            // The light on it stays, the label turns.
            for side in [0.0, PI] {
                let shine = |i: usize| center + 25.0 * egui::Vec2::angled(side - 0.9 + 0.05 * i as f32);
                p.add(Shape::line((0..12).map(shine).collect(), Stroke::new(7.0, bright(0.08))));
            }
            p.circle_filled(center, 12.0, t::COPPER);
            p.circle_filled(center + 7.0 * egui::Vec2::angled(time * 2.0), 2.2, dark);
            p.circle_filled(center, 2.2, rgb(0x17100F));
        }
        Scene::Keys => {
            let count = ((room - 16.0) / 17.0) as usize;
            let key = |i: usize| tile.right() - 14.0 - 17.0 * (i + 1) as f32;
            let pressed = |i: usize| (time * 1.1 - i as f32 * 0.8).sin().max(0.0).powi(6);
            for i in 0..count {
                let top = tile.bottom() - 48.0 + 4.0 * pressed(i);
                let white = Rect::from_min_max(pos2(key(i), top), pos2(key(i) + 15.0, tile.bottom() - 9.0));
                p.rect_filled(white, 3.0, t::mix(rgb(0xF4E6D2), t::APRICOT, 0.8 * pressed(i)));
            }
            for i in (0..count.saturating_sub(1)).filter(|i| i % 7 != 2 && i % 7 != 6) {
                let black = Rect::from_min_size(pos2(key(i) - 6.0, tile.bottom() - 48.0), vec2(10.0, 23.0));
                p.rect_filled(black, 2.0, rgb(0x1B1210));
            }
        }
        Scene::Sun => {
            let sun = center - vec2(4.0, 0.0);
            anim::glow(p, sun, 62.0, bright(0.16));
            // Its lower half is cut into slices, which travel down and get thinner.
            let slice = |from: f32, to: f32| {
                let edge = |y: f32, side: f32| sun + 30.0 * vec2(side * (1.0 - y * y).max(0.0).sqrt(), y);
                let height = |i: usize| from + (to - from) * i as f32 / 12.0;
                let right = (0..=12).map(|i| edge(height(i), 1.0));
                let left = (0..=12).rev().map(|i| edge(height(i), -1.0));
                let color = t::mix(rgb(0xFFE08A), rgb(0xF39A4E), 0.5 + 0.25 * (from + to));
                p.add(Shape::convex_polygon(right.chain(left).collect(), color, Stroke::NONE));
            };
            slice(-1.0, 0.0);
            for i in 0..4 {
                let from = (i as f32 + (time * 0.25).fract()) * 0.26 - 0.02;
                let to = (from + 0.19 - 0.13 * from).min(0.995);
                if to > from + 0.02 {
                    slice(from.max(-0.02), to);
                }
            }
        }
        Scene::Night => {
            for i in 0..16 {
                let at = pos2(left + (room - 14.0) * chance(i, 5.0), tile.top() + 8.0 + 48.0 * chance(i, 6.0));
                let twinkle = 0.35 + 0.55 * (time * (0.8 + chance(i, 7.0)) + TAU * chance(i, 8.0)).sin().abs();
                p.circle_filled(at, 0.8 + 0.9 * chance(i, 9.0), bright(twinkle));
            }
            let moon = center - vec2(0.0, 14.0);
            anim::glow(p, moon, 44.0, bright(0.20));
            let crescent = |i: usize| {
                // The outer edge down, and a flatter inner edge back up.
                let turn = PI * (i % 17) as f32 / 16.0 - PI / 2.0;
                match i < 17 {
                    true => moon + 16.0 * vec2(-turn.cos(), turn.sin()),
                    false => moon + 16.0 * vec2(-0.45 * turn.cos(), -turn.sin()),
                }
            };
            let points: Vec<Pos2> = (0..34).map(crescent).collect();
            let mut mesh = egui::Mesh::default();
            for i in 0..17_u32 {
                mesh.colored_vertex(points[i as usize], rgb(0xFFF1D0));
                mesh.colored_vertex(points[33 - i as usize], rgb(0xFFF1D0));
                if i > 0 {
                    mesh.add_triangle(2 * i - 2, 2 * i - 1, 2 * i);
                    mesh.add_triangle(2 * i - 1, 2 * i, 2 * i + 1);
                }
            }
            p.add(Shape::mesh(mesh));
            for (i, amount) in [0.35, 0.05].into_iter().enumerate() {
                let i = i as f32;
                let top = move |x: f32| 0.70 + 0.12 * i + 0.07 * (x * (7.0 - 2.0 * i) + 1.0 + 2.0 * i).sin();
                anim::under(p, tile, RADIUS, top, t::mix(rgb(0x0E0F24), light, amount));
            }
        }
    }
}
