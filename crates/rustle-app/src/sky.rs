//! The landscape on Home, which looks different in the morning, by day, in the evening and at night.

use std::f32::consts::{PI, TAU};

use eframe::egui::{Color32, Painter, Rect, Vec2, pos2, vec2};

use crate::anim;
use crate::theme as t;

struct Scene {
    /// From left to right.
    sky: [u32; 2],
    /// From the farthest to the nearest.
    hills: [u32; 3],
    light: u32,
    /// How far above the middle the sun or moon stands.
    height: f32,
    leaves: [u32; 2],
}

const MORNING: Scene = Scene {
    sky: [0x5B4A6B, 0xE09A7A],
    hills: [0xA8604F, 0x7A4347, 0x4B2C36],
    light: 0xFFE0B0,
    height: 2.0,
    leaves: [0xF0A070, 0xFFD9A8],
};
const DAY: Scene = Scene {
    sky: [0x35617A, 0x7FAFB5],
    hills: [0x4C7A60, 0x3F6B57, 0x274A41],
    light: 0xFFF0C4,
    height: 38.0,
    leaves: [0xA8C97A, 0xE6E39A],
};
const EVENING: Scene = Scene {
    sky: [0x43243F, 0xC55A3A],
    hills: [0x9A3F2B, 0x6A2A28, 0x3D1A22],
    light: 0xFFB37A,
    height: 6.0,
    leaves: [0xF08A56, 0xFFC290],
};
const NIGHT: Scene = Scene {
    sky: [0x141630, 0x363567],
    hills: [0x2B2D59, 0x1E2045, 0x13142E],
    light: 0xFFF1D0,
    height: 34.0,
    leaves: [0x6A6CB0, 0xA9A8DC],
};

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub fn draw(p: &Painter, place: Rect, hour: u8, time: f64) {
    let scene = match hour {
        5..=10 => MORNING,
        11..=17 => DAY,
        18..=21 => EVENING,
        _ => NIGHT,
    };
    let is_night = !(5..=21).contains(&hour);
    let sky = scene.sky.map(rgb);
    anim::across(p, place, 14.0, sky);
    if is_night {
        stars(p, place, time);
    }
    let swing = |speed: f64, by: f32| (time * speed).sin() as f32 * by;
    let light = place.right_center() + vec2(-150.0 + swing(0.21, 14.0), -scene.height + swing(0.33, 6.0));
    let color = rgb(scene.light);
    anim::glow(p, light, 150.0, color.gamma_multiply(if is_night { 0.22 } else { 0.42 }));
    p.circle_filled(light, if is_night { 26.0 } else { 34.0 }, color);
    if is_night {
        for (x, y, size) in [(-8.0, -6.0, 5.0), (7.0, 4.0, 6.5), (-5.0, 11.0, 3.5), (10.0, -11.0, 3.0)] {
            p.circle_filled(light + vec2(x, y), size, t::mix(color, sky[1], 0.16));
        }
    }
    anim::hills(p, place, time, scene.hills.map(rgb));
    for i in 0..6 {
        let part = ((time * 0.035 + f64::from(i) * 0.171).fract()) as f32;
        let at = pos2(
            place.left() + place.width() * (1.05 - 1.1 * part),
            place.top() + 40.0 + 18.0 * i as f32 + 16.0 * (part * 14.0 + i as f32).sin(),
        );
        t::leaf(p, at, 17.0, part * 9.0 + i as f32, scene.leaves.map(rgb), 0.75 * (part * PI).sin());
    }
}

fn stars(p: &Painter, place: Rect, time: f64) {
    // Always at the same places.
    let chance = |i: usize, salt: f32| ((i as f32 * 12.9898 + salt * 78.233).sin() * 43_758.547).fract().abs();
    for i in 0..60 {
        let inside = place.shrink(8.0);
        let at = inside.min + inside.size() * Vec2::new(chance(i, 1.0), 0.62 * chance(i, 2.0));
        let twinkle = 0.5 + 0.5 * (time as f32 * (0.5 + chance(i, 3.0)) + TAU * chance(i, 4.0)).sin();
        p.circle_filled(at, 0.6 + 0.9 * chance(i, 5.0), Color32::WHITE.gamma_multiply(0.2 + 0.6 * twinkle));
    }
}
