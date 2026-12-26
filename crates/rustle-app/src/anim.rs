//! Movement and light that several parts of the window share.

use std::time::Instant;

use eframe::egui::{self, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Ui, pos2, vec2};

use crate::theme as t;

pub fn ease_out(part: f32) -> f32 {
    1.0 - (1.0 - part.clamp(0.0, 1.0)).powi(3)
}

/// Whether the listener wants things to stay still, said once per frame.
pub fn keep_still(ui: &Ui, still: bool) {
    let id = egui::Id::unique("still");
    let before = ui.data_mut(|data| std::mem::replace(data.get_temp_mut_or_default::<bool>(id), still));
    if before != still {
        // Menus and buttons fade by themselves.
        let time = if still { 0.0 } else { egui::Style::default().animation_time };
        ui.ctx().all_styles_mut(|style| style.animation_time = time);
    }
}

pub fn is_still(ui: &Ui) -> bool {
    ui.data(|data| data.get_temp(egui::Id::unique("still"))).unwrap_or(false)
}

/// How far the answer to a press has come, from 0 to 1. A change of `state` counts as well,
/// because a shortcut does the same as the button.
pub fn reaction(ui: &Ui, id: egui::Id, pressed: bool, state: u32) -> f32 {
    const LASTS: f64 = 0.45;
    let (id, time) = (id.with("reaction"), ui.input(|input| input.time));
    let (at, before) = ui.data(|data| data.get_temp::<(f64, u32)>(id)).unwrap_or((-LASTS, state));
    let at = if pressed || before != state { time } else { at };
    ui.data_mut(|data| data.insert_temp(id, (at, state)));
    let part = ((time - at) / LASTS) as f32;
    if part >= 1.0 || is_still(ui) {
        return 1.0;
    }
    ui.ctx().request_repaint();
    part
}

/// A ring that spreads from something that was pressed, and fades. It gets as far as `reach`.
pub fn ripple(ui: &Ui, rect: Rect, radius: f32, reach: f32, color: Color32, part: f32) {
    if part < 1.0 {
        let far = reach * ease_out(part);
        let ring = egui::Stroke::new(3.0 * (1.0 - part), color.gamma_multiply(0.8 * (1.0 - part)));
        ui.painter().rect_stroke(rect.expand(far), radius + far, ring, egui::StrokeKind::Middle);
    }
}

/// A soft light on a surface, wherever the pointer is.
pub fn light(ui: &Ui, rect: Rect, radius: f32, strength: f32) {
    if strength < 0.004 || is_still(ui) {
        return;
    }
    if let Some(at) = ui.input(|input| input.pointer.latest_pos()) {
        shine(ui.painter(), rect, radius, at, 170.0, Color32::WHITE.gamma_multiply(strength));
    }
}

/// A light at some place that only falls on a surface with round corners.
pub fn shine(p: &Painter, rect: Rect, radius: f32, at: Pos2, reach: f32, color: Color32) {
    const GRID: f32 = 15.0;
    let across = (rect.width() / GRID).clamp(4.0, 90.0) as usize;
    let down = (rect.height() / GRID).clamp(2.0, 30.0) as u32;
    let mut mesh = egui::Mesh::default();
    for (i, (along, cut)) in (0_u32..).zip(rounded(rect.width(), radius, across)) {
        let x = rect.left() + along;
        for k in 0..=down {
            let y = rect.top() + cut + (rect.height() - 2.0 * cut) * k as f32 / down as f32;
            let far = ((x - at.x).hypot(y - at.y) / reach).min(1.0);
            mesh.colored_vertex(pos2(x, y), color.gamma_multiply((1.0 - far * far).powi(2)));
            if i > 0 && k > 0 {
                let here = i * (down + 1) + k;
                let beside = here - down - 1;
                mesh.add_triangle(beside - 1, beside, here - 1);
                mesh.add_triangle(beside, here - 1, here);
            }
        }
    }
    p.add(Shape::mesh(mesh));
}

/// From 0 to 1 after something happened, softly landing. Keeps drawing until it is there.
pub fn arrive(ui: &Ui, since: Instant, delay: f32, reduced: bool) -> f32 {
    const DURATION: f32 = 0.42;
    let part = (since.elapsed().as_secs_f32() - delay) / DURATION;
    if reduced || part >= 1.0 {
        return 1.0;
    }
    ui.ctx().request_repaint();
    ease_out(part)
}

/// For how many seconds something has been on screen. Begins again after it was away.
pub fn appeared(ui: &Ui, id: egui::Id) -> f32 {
    let (time, pass) = (ui.input(|input| input.time), ui.ctx().cumulative_pass_nr());
    ui.data_mut(|data| {
        let (since, last) = data.get_temp_mut_or_insert_with(id, || (time, pass));
        if pass > *last + 1 {
            *since = time;
        }
        *last = pass;
        (time - *since) as f32
    })
}

/// Moves to a new place instead of jumping there. What was not on screen a moment ago is
/// at its place at once.
pub fn glide(ui: &Ui, id: egui::Id, to: f32, reduced: bool) -> f32 {
    let pass = ui.ctx().cumulative_pass_nr();
    let step = 1.0 - (-13.0 * ui.input(|input| input.stable_dt).min(0.05)).exp();
    let (before, last) = ui.data(|data| data.get_temp::<(f32, u64)>(id)).unwrap_or((to, pass));
    let mut at = before + (to - before) * step;
    if reduced || pass > last + 1 || (to - at).abs() < 0.3 {
        at = to;
    } else {
        ui.ctx().request_repaint();
    }
    ui.data_mut(|data| data.insert_temp(id, (at, pass)));
    at
}

/// Lands a little too far and comes back, like something with weight.
pub fn spring(seconds: f32) -> f32 {
    let time = seconds.max(0.0);
    1.0 - (-6.5 * time).exp() * ((5.0 * time).cos() + 1.3 * (5.0 * time).sin())
}

/// Uncovers a new page from below, behind three ribbons that sweep up. The small sister of
/// the DJ's entrance.
pub fn swoosh(ui: &Ui, rect: Rect, since: Instant) {
    const DURATION: f32 = 0.62;
    const RADIUS: f32 = 14.0;
    let part = since.elapsed().as_secs_f32() / DURATION;
    if part >= 1.0 {
        return;
    }
    ui.ctx().request_repaint();
    // The right side leads, and all of it is past the top at the end.
    let edge = |x: f32, late: f32| {
        let part = ((part - late) / (1.0 - late)).clamp(0.0, 1.0);
        let up = ease_out(part) * 1.5 - 0.42 * (1.0 - x).powi(2) - 0.05 * (x * 5.0 + part * 3.0).sin();
        rect.bottom() - up.clamp(0.0, 1.0) * rect.height()
    };
    // Closer together at the sides, for round corners.
    let round = (0..=5).map(|i| RADIUS * i as f32 / 5.0);
    let middle = (1..44).map(|i| RADIUS + (rect.width() - 2.0 * RADIUS) * i as f32 / 44.0);
    let columns: Vec<f32> = round.clone().chain(middle).chain(round.rev().map(|x| rect.width() - x)).collect();
    let corner = |x: f32| {
        let inside = RADIUS - x.min(rect.width() - x).clamp(0.0, RADIUS);
        RADIUS - (RADIUS * RADIUS - inside * inside).max(0.0).sqrt()
    };
    let band = |above: &dyn Fn(f32) -> f32, below: &dyn Fn(f32) -> f32, color: Color32| {
        let mut mesh = egui::Mesh::default();
        for (i, along) in columns.iter().enumerate() {
            let (x, at) = (along / rect.width(), rect.left() + along);
            let within = |y: f32| y.clamp(rect.top() + corner(*along), rect.bottom() - corner(*along));
            mesh.colored_vertex(pos2(at, within(above(x))), color);
            mesh.colored_vertex(pos2(at, within(below(x))), color);
            if i > 0 {
                let here = i as u32 * 2;
                mesh.add_triangle(here - 2, here - 1, here);
                mesh.add_triangle(here - 1, here, here + 1);
            }
        }
        ui.painter().add(Shape::mesh(mesh));
    };
    let ribbons = [(0.0, t::RUST), (0.05, t::COPPER), (0.10, t::APRICOT)];
    band(&|_| rect.top(), &|x| edge(x, 0.0), t::PANEL);
    for (i, (late, color)) in ribbons.into_iter().enumerate() {
        let next = ribbons.get(i + 1).map_or(0.14, |(late, _)| *late);
        band(&|x| edge(x, late), &|x| edge(x, next), color);
    }
}

/// Places from left to right, closer together where the corners are round, and how much is
/// cut off above and below at each of them.
fn rounded(wide: f32, radius: f32, middle: usize) -> impl Iterator<Item = (f32, f32)> {
    let side = (0..=6).map(move |i| radius * i as f32 / 6.0);
    let inner = (1..middle).map(move |i| radius + (wide - 2.0 * radius) * i as f32 / middle as f32);
    side.clone().chain(inner).chain(side.rev().map(move |x| wide - x)).map(move |x| {
        let inside = radius - x.min(wide - x).clamp(0.0, radius);
        (x, radius - (radius * radius - inside * inside).max(0.0).sqrt())
    })
}

/// A strip of triangles from left to right.
fn strip(p: &Painter, columns: impl Iterator<Item = (f32, [f32; 2], Color32)>) {
    let mut mesh = egui::Mesh::default();
    for (i, (x, ends, color)) in columns.enumerate() {
        ends.into_iter().for_each(|y| mesh.colored_vertex(pos2(x, y), color));
        if i > 0 {
            let here = 2 * i as u32;
            mesh.add_triangle(here - 2, here - 1, here);
            mesh.add_triangle(here - 1, here, here + 1);
        }
    }
    p.add(Shape::mesh(mesh));
}

/// A round rectangle that changes its color from left to right.
pub fn across(p: &Painter, rect: Rect, radius: f32, [from, to]: [Color32; 2]) {
    let column = |(x, cut): (f32, f32)| {
        (rect.left() + x, [rect.top() + cut, rect.bottom() - cut], t::mix(from, to, x / rect.width()))
    };
    strip(p, rounded(rect.width(), radius, 6).map(column));
}

/// Fills a round rectangle up to a curve. `top` is 0 at the upper edge and 1 at the lower one.
pub fn under(p: &Painter, rect: Rect, radius: f32, top: impl Fn(f32) -> f32, color: Color32) {
    let column = |(x, cut): (f32, f32)| {
        let bottom = rect.bottom() - cut;
        let y = rect.top() + rect.height() * top(x / rect.width());
        (rect.left() + x, [y.clamp(rect.top() + cut, bottom), bottom], color)
    };
    strip(p, rounded(rect.width(), radius, 32).map(column));
}

/// For music without a cover.
pub const PLAIN: Wash = {
    let (a, b, c) = ([74.0, 34.0, 20.0], [40.0, 26.0, 24.0], [96.0, 48.0, 28.0]);
    [a, b, b, a, c, a, b, b, b, c, a, b, a, b, c, a]
};

/// Glides to other colors, and returns those to show now.
pub fn blend(ui: &Ui, id: egui::Id, wanted: &Wash, reduced: bool) -> Wash {
    let mut shown = ui.data(|data| data.get_temp::<Wash>(id)).unwrap_or(*wanted);
    let step = if reduced { 1.0 } else { 1.0 - (-2.2 * ui.input(|input| input.stable_dt).min(0.1)).exp() };
    for (shown, wanted) in shown.iter_mut().flatten().zip(wanted.iter().flatten()) {
        *shown += (wanted - *shown) * step;
    }
    ui.data_mut(|data| data.insert_temp(id, shown));
    shown
}

/// Colors of a cover on a grid of four by four, as if seen from far away.
pub type Wash = [[f32; 3]; 16];

/// Richer colors, but always dark enough for white text.
pub fn deep(color: [f32; 3]) -> [f32; 3] {
    let light = |[r, g, b]: [f32; 3]| 0.30 * r + 0.59 * g + 0.11 * b;
    let gray = light(color);
    let rich = color.map(|part| (gray + (part - gray) * 1.55).clamp(0.0, 255.0));
    let scale = (light(rich).clamp(20.0, 72.0) / light(rich).max(1.0)).min(3.0);
    rich.map(|part| part * scale)
}

/// The colors of a cover, slowly stirred into each other.
pub fn flow(p: &Painter, rect: Rect, radius: f32, colors: &Wash, time: f64) {
    const ROWS: u32 = 18;
    let at = |x: usize, y: usize| colors[y * 4 + x];
    let sample = |u: f32, v: f32| {
        let (x, y) = (u.clamp(0.0, 1.0) * 3.0, v.clamp(0.0, 1.0) * 3.0);
        let (i, k) = ((x as usize).min(2), (y as usize).min(2));
        let soft = |part: f32| part * part * (3.0 - 2.0 * part);
        let (a, b) = (soft(x - i as f32), soft(y - k as f32));
        let channel = |c: usize| {
            let above = at(i, k)[c] * (1.0 - a) + at(i + 1, k)[c] * a;
            let below = at(i, k + 1)[c] * (1.0 - a) + at(i + 1, k + 1)[c] * a;
            (above * (1.0 - b) + below * b) as u8
        };
        Color32::from_rgb(channel(0), channel(1), channel(2))
    };
    let turn = |speed: f64, start: f64| (time * speed + start).sin() as f32;
    let stirred = |u: f32, v: f32| {
        let (x, y) = (u - 0.5, v - 0.5);
        let far = x.hypot(y);
        let angle = 2.4 * turn(0.13, 0.0) * (1.0 - far) + 1.2 * turn(0.09, 1.0);
        let (sin, cos) = angle.sin_cos();
        let (x, y) = (x * cos - y * sin, x * sin + y * cos);
        let wave = |place: f32, speed: f64| (place * 5.0 + (time * speed) as f32).sin() * 0.13;
        sample(0.5 + 0.9 * x + wave(y, 0.47), 0.5 + 0.9 * y + wave(x, -0.38))
    };
    let mut xs: Vec<f32> = (0..=6).map(|i| radius * i as f32 / 6.0).collect();
    let inner = rect.width() - 2.0 * radius;
    xs.extend((1..28).map(|i| radius + inner * i as f32 / 28.0));
    xs.extend((0..=6).rev().map(|i| rect.width() - radius * i as f32 / 6.0));
    let mut mesh = egui::Mesh::default();
    for (i, x) in xs.into_iter().enumerate() {
        let inside = radius - x.min(rect.width() - x).clamp(0.0, radius);
        let cut = radius - (radius * radius - inside * inside).max(0.0).sqrt();
        for k in 0..=ROWS {
            let y = cut + (rect.height() - 2.0 * cut) * k as f32 / ROWS as f32;
            mesh.colored_vertex(rect.min + vec2(x, y), stirred(x / rect.width(), y / rect.height()));
            if i > 0 && k > 0 {
                let here = i as u32 * (ROWS + 1) + k;
                let beside = here - ROWS - 1;
                mesh.add_triangle(beside - 1, beside, here - 1);
                mesh.add_triangle(beside, here - 1, here);
            }
        }
    }
    p.add(Shape::mesh(mesh));
}

/// A soft round light.
pub fn glow(p: &Painter, center: Pos2, radius: f32, color: Color32) {
    const AROUND: u32 = 36;
    const RINGS: u32 = 6;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, color);
    for ring in 1..=RINGS {
        let part = ring as f32 / RINGS as f32;
        let color = color.gamma_multiply((1.0 - part * part).powi(2));
        for i in 0..AROUND {
            let angle = std::f32::consts::TAU * i as f32 / AROUND as f32;
            mesh.colored_vertex(center + vec2(angle.cos(), angle.sin()) * radius * part, color);
            let (here, beside) = (1 + (ring - 1) * AROUND + i, 1 + (ring - 1) * AROUND + (i + 1) % AROUND);
            if ring == 1 {
                mesh.add_triangle(0, here, beside);
            } else {
                mesh.add_triangle(here - AROUND, beside - AROUND, here);
                mesh.add_triangle(beside - AROUND, here, beside);
            }
        }
    }
    p.add(Shape::mesh(mesh));
}

/// The place of something that is still on its way, with a light passing over it.
pub fn waiting(p: &Painter, rect: Rect, radius: f32, time: f64) {
    p.rect_filled(rect, radius, t::RAISED);
    let at = ((time * 0.8 + f64::from(rect.top()) * 0.0008).fract() as f32 * 1.8 - 0.4) * rect.width();
    let light = Rect::from_min_max(pos2(rect.left() + at, rect.top()), pos2(rect.left() + at + 70.0, rect.bottom()));
    let light = light.intersect(rect.shrink2(vec2(radius * 0.4, 0.0)));
    if light.is_positive() {
        p.rect_filled(light, CornerRadius::same(4), t::HOVER.gamma_multiply(0.8));
    }
}

/// A small level meter for the song that is playing.
pub fn meter(p: &Painter, center: Pos2, color: Color32, time: f64, moving: bool) {
    for i in 0..3 {
        let swing = (time * (6.1 + 1.7 * f64::from(i)) + f64::from(i) * 1.9).sin() * (time * 2.3).cos();
        let tall = if moving { 8.0 + 5.0 * swing as f32 } else { 4.0 };
        let x = center.x + (i as f32 - 1.0) * 5.0;
        p.rect_filled(
            Rect::from_min_max(pos2(x - 1.5, center.y + 7.0 - tall), pos2(x + 1.5, center.y + 7.0)),
            1.0,
            color,
        );
    }
}

/// Color that fades out downwards, with the round upper corners of a panel.
pub fn shade(p: &Painter, rect: Rect, radius: f32, color: Color32) {
    const COLUMNS: usize = 48;
    let mut mesh = egui::Mesh::default();
    let mut column = |i: u32, x: f32| {
        let inside = radius - (x - rect.left()).min(rect.right() - x).clamp(0.0, radius);
        let top = rect.top() + radius - (radius * radius - inside * inside).max(0.0).sqrt();
        let fade = (top - rect.top()) / rect.height();
        mesh.colored_vertex(pos2(x, top), color.gamma_multiply(1.0 - fade));
        mesh.colored_vertex(pos2(x, rect.bottom()), Color32::TRANSPARENT);
        if i > 0 {
            mesh.add_triangle(2 * i - 2, 2 * i - 1, 2 * i);
            mesh.add_triangle(2 * i - 1, 2 * i, 2 * i + 1);
        }
    };
    let corner = |k: usize| radius * k as f32 / 12.0;
    let xs = (0..12)
        .map(|k| rect.left() + corner(k))
        .chain((0..=COLUMNS).map(|k| rect.left() + radius + (rect.width() - 2.0 * radius) * k as f32 / COLUMNS as f32))
        .chain((0..12).rev().map(|k| rect.right() - corner(k)));
    for (i, x) in xs.enumerate() {
        column(i as u32, x);
    }
    p.add(Shape::mesh(mesh));
}

/// Hills that roll slowly, for the header of Home.
pub fn hills(p: &Painter, rect: Rect, time: f64, colors: [Color32; 3]) {
    for (layer, color) in colors.into_iter().enumerate() {
        let mut mesh = egui::Mesh::default();
        let depth = layer as f32;
        for (i, (along, cut)) in (0_u32..).zip(rounded(rect.width(), 14.0, 52)) {
            let part = along / rect.width();
            let phase = (time * (0.22 + 0.09 * f64::from(depth))) as f32;
            let wave = (part * (4.2 + depth * 1.3) + phase + depth * 2.1).sin() * 0.6
                + (part * 9.0 - phase * 1.4).sin() * 0.25;
            let top = rect.bottom() - rect.height() * (0.46 - 0.12 * depth) - wave * rect.height() * 0.13;
            let bottom = rect.bottom() - cut;
            let x = rect.left() + along;
            mesh.colored_vertex(pos2(x, top - 1.5), Color32::TRANSPARENT);
            mesh.colored_vertex(pos2(x, top), color);
            mesh.colored_vertex(pos2(x, bottom), color);
            if i > 0 {
                for k in 0..2 {
                    let at = 3 * i + k;
                    mesh.add_triangle(at - 3, at - 2, at);
                    mesh.add_triangle(at - 2, at, at + 1);
                }
            }
        }
        p.add(Shape::mesh(mesh));
    }
}
