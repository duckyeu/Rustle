//! Colors, type and the small drawing helpers that everything on screen shares.

use std::sync::Arc;

use eframe::egui::epaint::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2,
    pos2, vec2,
};

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const WINDOW: Color32 = rgb(0x120F0E);
pub const PANEL: Color32 = rgb(0x1A1614);
/// Menus and dialogs, which float above everything else.
pub const MENU: Color32 = rgb(0x171210);
pub const RAISED: Color32 = rgb(0x241E1B);
pub const HOVER: Color32 = rgb(0x2E2723);
pub const ACTIVE: Color32 = rgb(0x3A312C);
pub const TEXT: Color32 = rgb(0xF6EFEA);
pub const SECOND: Color32 = rgb(0xBDB0A7);
pub const MUTED: Color32 = rgb(0xAA9D93);
pub const COPPER: Color32 = rgb(0xF08A5D);
pub const APRICOT: Color32 = rgb(0xFFB98A);
pub const RUST: Color32 = rgb(0x9C3D16);
pub const DANGER: Color32 = rgb(0xFF8078);
pub const ON_COPPER: Color32 = rgb(0x1B0E07);

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// For words that are the main thing on screen.
pub fn heavy(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heavy".into()))
}

/// Uses the fonts that come with Windows. Without them, the built-in font steps in.
pub fn install(ctx: &egui::Context) {
    // Everything is made for the sizes the window can have, and zooming would leave them.
    ctx.options_mut(|options| options.zoom_with_keyboard = false);
    let mut fonts = FontDefinitions::default();
    let folder = std::env::var_os("SystemRoot").map(|root| std::path::Path::new(&root).join("Fonts"));
    let mut load = |file: &str, name: &str| {
        let bytes = folder.as_ref().and_then(|folder| std::fs::read(folder.join(file)).ok());
        if let Some(bytes) = bytes {
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            return true;
        }
        false
    };
    let (plain, strong) = (load("segoeui.ttf", "segoe"), load("seguisb.ttf", "segoe-bold"));
    let strongest = load("segoeuib.ttf", "segoe-heavy");
    let mut family = fonts.families[&FontFamily::Proportional].clone();
    if strong {
        family.insert(0, "segoe-bold".into());
    }
    fonts.families.insert(FontFamily::Name("bold".into()), family.clone());
    if strongest {
        family.insert(0, "segoe-heavy".into());
    }
    fonts.families.insert(FontFamily::Name("heavy".into()), family);
    if plain {
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    ctx.set_fonts(fonts);
    ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new()));
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.visuals.panel_fill = WINDOW;
        style.visuals.window_fill = MENU;
        style.visuals.window_stroke = Stroke::new(1.0, HOVER);
        style.visuals.menu_corner_radius = 15.into();
        style.visuals.popup_shadow =
            egui::Shadow { offset: [0, 12], blur: 36, spread: 0, color: Color32::from_black_alpha(150) };
        style.spacing.menu_margin = egui::Margin::same(6);
        style.visuals.override_text_color = Some(TEXT);
        style.visuals.selection.bg_fill = RUST;
        style.visuals.widgets.hovered.weak_bg_fill = HOVER;
        style.visuals.text_cursor.stroke = Stroke::new(1.5, COPPER);
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        style.interaction.selectable_labels = false;
    });
}

/// One line of text that ends in "…" if it does not fit. Returns where it was drawn.
pub fn line(p: &Painter, at: Pos2, anchor: Align2, text: &str, font: FontId, color: Color32, width: f32) -> Rect {
    let mut job = LayoutJob::simple_singleline(text.replace('\n', " "), font, color);
    job.wrap = TextWrapping::truncate_at_width(width.max(8.0));
    let galley = p.layout_job(job);
    let rect = anchor.anchor_size(at, galley.size());
    p.galley(rect.min, galley, color);
    rect
}

/// Like [`line`], but on as many lines as it takes. What Rustle has to say is never cut off.
pub fn lines(p: &Painter, at: Pos2, anchor: Align2, text: &str, font: FontId, color: Color32, width: f32) -> Rect {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, width.max(8.0));
    job.halign = anchor.x();
    let galley = p.layout_job(job);
    let rect = anchor.anchor_size(at, galley.size());
    p.galley(pos2(at.x, rect.top()), galley, color);
    rect
}

pub fn mix(a: Color32, b: Color32, amount: f32) -> Color32 {
    a.lerp_to_gamma(b, amount.clamp(0.0, 1.0))
}

/// The same color, but never so bright that light words on it cannot be read.
pub fn behind_words(color: Color32) -> Color32 {
    const BRIGHTEST: f32 = 0.10;
    let light = egui::Rgba::from(color);
    let bright = 0.2126 * light.r() + 0.7152 * light.g() + 0.0722 * light.b();
    if bright <= BRIGHTEST {
        return color;
    }
    let [r, g, b] = [light.r(), light.g(), light.b()].map(|part| part * BRIGHTEST / bright);
    egui::Rgba::from_rgb(r, g, b).into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Next,
    Previous,
    Shuffle,
    Repeat,
    RepeatOne,
    Search,
    Home,
    Heart,
    Queue,
    Back,
    Forward,
    Close,
    Compass,
    Person,
    Tune,
    HeartLine,
    Plus,
    More,
    Share,
    Microphone,
    Expand,
    Shrink,
    Disc,
    Folder,
    Radio,
    Link,
    Copy,
    Pencil,
    Bin,
    Leave,
    Picture,
    People,
    Chart,
    Turn,
    Lock,
    Globe,
    Check,
    Translate,
}

/// Rustle's own icons, drawn on a grid that runs from -1 to 1.
pub fn icon(p: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    turned(p, icon, center, size, color, 0.0, 1.0);
}

/// An icon made of lines, turned clockwise by `angle`. It flips over while `tall` goes
/// from 1 to -1.
pub fn turned(p: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32, angle: f32, tall: f32) {
    let (sin, cos) = angle.sin_cos();
    let at = |x: f32, y: f32| {
        let y = y * tall;
        center + vec2(x * cos - y * sin, x * sin + y * cos) * (size / 2.0)
    };
    let stroke = Stroke::new((size / 10.0).max(1.4), color);
    let path = |points: &[(f32, f32)]| {
        p.add(Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), stroke));
    };
    let solid = |points: &[(f32, f32)]| {
        let points = points.iter().map(|&(x, y)| at(x, y)).collect();
        // The outline in the same color rounds the corners.
        p.add(Shape::convex_polygon(points, color, Stroke::new(size / 9.0, color)));
    };
    let bar = |x: f32, half: f32, tall: f32| {
        p.rect_filled(Rect::from_min_max(at(x - half, -tall), at(x + half, tall)), size * 0.06, color);
    };
    let ring = |x: f32, y: f32, radius: f32| p.circle_stroke(at(x, y), radius * size / 2.0, stroke);
    match icon {
        Icon::Play => solid(&[(-0.45, -0.68), (0.68, 0.0), (-0.45, 0.68)]),
        Icon::Pause => {
            bar(-0.38, 0.2, 0.75);
            bar(0.38, 0.2, 0.75);
        }
        Icon::Next => {
            solid(&[(-0.65, -0.6), (0.3, 0.0), (-0.65, 0.6)]);
            bar(0.65, 0.11, 0.68);
        }
        Icon::Previous => {
            solid(&[(0.65, -0.6), (-0.3, 0.0), (0.65, 0.6)]);
            bar(-0.65, 0.11, 0.68);
        }
        Icon::Shuffle => {
            path(&[(-0.9, -0.5), (-0.45, -0.5), (0.4, 0.5), (0.85, 0.5)]);
            path(&[(-0.9, 0.5), (-0.45, 0.5), (-0.2, 0.2)]);
            path(&[(0.15, -0.2), (0.4, -0.5), (0.85, -0.5)]);
            path(&[(0.6, -0.8), (0.9, -0.5), (0.6, -0.2)]);
            path(&[(0.6, 0.2), (0.9, 0.5), (0.6, 0.8)]);
        }
        Icon::Repeat | Icon::RepeatOne => {
            path(&[(-0.8, 0.0), (-0.8, -0.3), (-0.6, -0.5), (0.75, -0.5)]);
            path(&[(0.5, -0.8), (0.8, -0.5), (0.5, -0.2)]);
            path(&[(0.8, 0.0), (0.8, 0.3), (0.6, 0.5), (-0.75, 0.5)]);
            path(&[(-0.5, 0.2), (-0.8, 0.5), (-0.5, 0.8)]);
            if icon == Icon::RepeatOne {
                p.circle_filled(at(0.0, 0.0), size * 0.11, color);
            }
        }
        Icon::Search => {
            ring(-0.15, -0.15, 0.58);
            path(&[(0.3, 0.3), (0.82, 0.82)]);
        }
        Icon::Home => {
            path(&[(-0.85, -0.02), (0.0, -0.8), (0.85, -0.02)]);
            path(&[(-0.6, -0.2), (-0.6, 0.78), (0.6, 0.78), (0.6, -0.2)]);
        }
        Icon::Queue => {
            path(&[(-0.85, -0.6), (0.85, -0.6)]);
            path(&[(-0.85, 0.0), (0.2, 0.0)]);
            path(&[(-0.85, 0.6), (0.2, 0.6)]);
            solid(&[(0.52, 0.02), (0.88, 0.3), (0.52, 0.58)]);
        }
        Icon::Compass => {
            ring(0.0, 0.0, 0.85);
            solid(&[(0.36, -0.36), (0.14, 0.14), (-0.36, 0.36), (-0.14, -0.14)]);
        }
        Icon::Tune => {
            for (y, x) in [(-0.45, 0.3), (0.45, -0.3)] {
                path(&[(-0.88, y), (x - 0.24, y)]);
                path(&[(x + 0.24, y), (0.88, y)]);
                ring(x, y, 0.24);
            }
        }
        // Both are equally large, because half of the line is outside.
        Icon::Heart => fill(p, center, heart(0.50, 0.17).map(|point| at(point.x, point.y)).collect(), color),
        Icon::HeartLine => {
            let edge = heart(0.42, 0.09).map(|point| at(point.x, point.y)).collect();
            p.add(Shape::closed_line(edge, stroke));
        }
        Icon::Expand | Icon::Shrink => {
            // Two arrows that point away from each other, or at each other.
            let (tip, end) = if icon == Icon::Expand { (0.78, 0.18) } else { (0.16, 0.8) };
            let back = if icon == Icon::Expand { tip - 0.5 } else { tip + 0.5 };
            for side in [1.0, -1.0] {
                path(&[(side * end, -side * end), (side * tip, -side * tip)]);
                path(&[(side * back, -side * tip), (side * tip, -side * tip), (side * tip, -side * back)]);
            }
        }
        Icon::Disc => {
            ring(0.0, 0.0, 0.85);
            ring(0.0, 0.0, 0.22);
        }
        Icon::Radio => {
            p.circle_filled(at(0.0, 0.0), size * 0.11, color);
            for (radius, side) in [(0.48, 1.0), (0.48, -1.0), (0.9, 1.0), (0.9, -1.0)] {
                let point = |i: i32| {
                    let (y, x) = (i as f32 * 0.16).sin_cos();
                    (side * radius * x, radius * y)
                };
                path(&(-5..=5).map(point).collect::<Vec<_>>());
            }
        }
        Icon::Link => {
            // Two links of a chain, one turned half around the other.
            for side in [1.0, -1.0] {
                let point = |&(x, y): &(f32, f32)| (side * x, side * y);
                let half = [(-0.12, 0.3), (0.14, 0.38), (0.36, 0.28), (0.76, -0.12), (0.84, -0.46), (0.7, -0.72)];
                let rest = [(0.7, -0.72), (0.44, -0.84), (0.12, -0.76), (-0.12, -0.54)];
                path(&half.iter().chain(&rest).map(point).collect::<Vec<_>>());
            }
        }
        Icon::Copy => {
            p.rect_stroke(
                Rect::from_min_max(at(-0.3, -0.3), at(0.85, 0.85)),
                size * 0.14,
                stroke,
                egui::StrokeKind::Middle,
            );
            path(&[(-0.6, 0.3), (-0.82, 0.2), (-0.85, -0.7), (-0.7, -0.85), (0.2, -0.82), (0.3, -0.6)]);
        }
        Icon::Pencil => {
            path(&[(-0.8, 0.8), (-0.7, 0.28), (0.4, -0.82), (0.82, -0.4), (-0.28, 0.7), (-0.8, 0.8)]);
            path(&[(0.14, -0.54), (0.54, -0.14)]);
        }
        Icon::Bin => {
            path(&[(-0.8, -0.52), (0.8, -0.52)]);
            path(&[(-0.3, -0.54), (-0.24, -0.86), (0.24, -0.86), (0.3, -0.54)]);
            path(&[(-0.6, -0.5), (-0.5, 0.86), (0.5, 0.86), (0.6, -0.5)]);
        }
        Icon::Picture => {
            let frame = Rect::from_min_max(at(-0.85, -0.72), at(0.85, 0.72));
            p.rect_stroke(frame, size * 0.12, stroke, egui::StrokeKind::Middle);
            p.circle_filled(at(-0.38, -0.26), size * 0.08, color);
            path(&[(-0.8, 0.5), (-0.25, 0.02), (0.1, 0.34), (0.42, 0.04), (0.82, 0.42)]);
        }
        Icon::Leave => {
            path(&[(-0.05, -0.8), (-0.8, -0.8), (-0.8, 0.8), (-0.05, 0.8)]);
            path(&[(-0.3, 0.0), (0.85, 0.0)]);
            path(&[(0.48, -0.38), (0.86, 0.0), (0.48, 0.38)]);
        }
        Icon::Folder => {
            path(&[(-0.85, 0.65), (-0.85, -0.6), (-0.25, -0.6), (0.0, -0.32), (0.85, -0.32), (0.85, 0.65)]);
            path(&[(-0.87, 0.65), (0.87, 0.65)]);
        }
        Icon::Plus => {
            path(&[(-0.75, 0.0), (0.75, 0.0)]);
            path(&[(0.0, -0.75), (0.0, 0.75)]);
        }
        Icon::More => {
            for x in [-0.65, 0.0, 0.65] {
                p.circle_filled(at(x, 0.0), size * 0.095, color);
            }
        }
        Icon::Share => {
            path(&[(-0.35, -0.1), (-0.7, -0.1), (-0.7, 0.85), (0.7, 0.85), (0.7, -0.1), (0.35, -0.1)]);
            path(&[(0.0, 0.4), (0.0, -0.85)]);
            path(&[(-0.36, -0.5), (0.0, -0.87), (0.36, -0.5)]);
        }
        Icon::Microphone => {
            ring(0.34, -0.36, 0.46);
            path(&[(-0.06, -0.2), (-0.86, 0.68), (-0.68, 0.86), (0.2, 0.06)]);
        }
        Icon::People => {
            ring(-0.26, -0.38, 0.36);
            path(&[(-0.95, 0.78), (-0.84, 0.42), (-0.5, 0.2), (-0.02, 0.2), (0.32, 0.42), (0.43, 0.78)]);
            // Somebody behind the first one.
            path(&[(0.34, -0.74), (0.58, -0.64), (0.7, -0.38), (0.58, -0.12), (0.36, -0.02)]);
            path(&[(0.56, 0.24), (0.84, 0.42), (0.95, 0.78)]);
        }
        Icon::Chart => {
            for (x, top) in [(-0.62, 0.12), (0.0, -0.8), (0.62, -0.32)] {
                p.rect_filled(Rect::from_min_max(at(x - 0.19, top), at(x + 0.19, 0.8)), size * 0.07, color);
            }
        }
        Icon::Person => {
            ring(0.0, -0.38, 0.4);
            path(&[(-0.75, 0.82), (-0.62, 0.42), (-0.25, 0.24), (0.25, 0.24), (0.62, 0.42), (0.75, 0.82)]);
        }
        Icon::Turn => {
            // Most of a circle, which ends in an arrow to the right.
            let round = (0..=20).map(|i| Vec2::angled(0.34 + 0.258 * i as f32) * 0.76);
            let round: Vec<(f32, f32)> = round.map(|point| (point.x, point.y)).collect();
            path(&round);
            path(&[(0.92, -0.72), (0.92, -0.14), (0.34, -0.14)]);
        }
        Icon::Lock => {
            let body = Rect::from_min_max(at(-0.66, -0.1), at(0.66, 0.84));
            p.rect_stroke(body, size * 0.12, stroke, egui::StrokeKind::Middle);
            let arch = (0..=12).map(|i| Vec2::angled(std::f32::consts::PI * (1.0 + i as f32 / 12.0)) * 0.4);
            let arch = arch.map(|point| (point.x, point.y - 0.46));
            path(&[(-0.4, -0.1)].into_iter().chain(arch).chain([(0.4, -0.1)]).collect::<Vec<_>>());
            p.circle_filled(at(0.0, 0.36), size * 0.075, color);
        }
        Icon::Globe => {
            ring(0.0, 0.0, 0.84);
            // A line of longitude on both sides, and the equator.
            let round = (0..=24).map(|i| Vec2::angled(std::f32::consts::TAU * i as f32 / 24.0));
            path(&round.map(|point| (0.38 * point.x, 0.84 * point.y)).collect::<Vec<_>>());
            path(&[(-0.82, 0.0), (0.82, 0.0)]);
        }
        Icon::Check => path(&[(-0.74, 0.08), (-0.24, 0.56), (0.76, -0.5)]),
        Icon::Translate => {
            // A sign from the East, and a letter from the West.
            path(&[(-0.95, -0.56), (0.15, -0.56)]);
            path(&[(-0.4, -0.88), (-0.4, -0.56)]);
            path(&[(-0.08, -0.54), (-0.3, -0.06), (-0.9, 0.36)]);
            path(&[(-0.72, -0.54), (-0.5, -0.08), (-0.04, 0.24)]);
            path(&[(0.06, 0.9), (0.48, -0.1), (0.9, 0.9)]);
            path(&[(0.22, 0.56), (0.74, 0.56)]);
        }
        Icon::Back => path(&[(0.3, -0.65), (-0.35, 0.0), (0.3, 0.65)]),
        Icon::Forward => path(&[(-0.3, -0.65), (0.35, 0.0), (-0.3, 0.65)]),
        Icon::Close => {
            path(&[(-0.55, -0.55), (0.55, 0.55)]);
            path(&[(0.55, -0.55), (-0.55, 0.55)]);
        }
    }
}

/// The edge of a heart: two round lobes, and straight sides down to a round tip.
fn heart(radius: f32, tip: f32) -> impl Iterator<Item = Vec2> {
    use std::f32::consts::FRAC_PI_2;
    let (lobe, end) = (vec2(0.41, -0.24), vec2(0.0, 0.66));
    // Where the lobes meet, and where a side touches both the lobe and the tip.
    let meet = -(-lobe.x / radius).acos();
    let side = (end - lobe).angle() - ((radius - tip) / (end - lobe).length()).acos();
    let arc = |center: Vec2, radius: f32, from: f32, to: f32, steps: u8| {
        (0..=steps).map(move |i| center + Vec2::angled(from + (to - from) * f32::from(i) / f32::from(steps)) * radius)
    };
    let right: Vec<Vec2> = arc(lobe, radius, meet, side, 18).chain(arc(end, tip, side, FRAC_PI_2, 4)).collect();
    let left: Vec<Vec2> = right[1..right.len() - 1].iter().rev().map(|point| vec2(-point.x, point.y)).collect();
    right.into_iter().chain(left)
}

/// Fills a shape of which every edge can be seen from `middle`. The edge is soft, and nothing
/// is painted twice, so that it can also fade.
fn fill(p: &Painter, middle: Pos2, edge: Vec<Pos2>, color: Color32) {
    let half = 0.5 / p.pixels_per_point();
    let count = edge.len();
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(middle, color);
    for (i, at) in edge.iter().enumerate() {
        let along = edge[(i + 1) % count] - edge[(i + count - 1) % count];
        let out = along.normalized().rot90() * half;
        let out = if out.dot(*at - middle) < 0.0 { -out } else { out };
        mesh.colored_vertex(*at - out, color);
        mesh.colored_vertex(*at + out, Color32::TRANSPARENT);
        let (here, next) = (1 + 2 * i as u32, 1 + 2 * ((i + 1) % count) as u32);
        mesh.add_triangle(0, here, next);
        mesh.add_triangle(here, here + 1, next);
        mesh.add_triangle(here + 1, next, next + 1);
    }
    p.add(Shape::mesh(mesh));
}

/// A loudspeaker with more waves the louder it is. They make room for a cross while `muted`
/// goes from 0 to 1.
pub fn speaker(p: &Painter, center: Pos2, size: f32, color: Color32, level: f32, muted: f32) {
    let at = |x: f32, y: f32| center + vec2(x, y) * (size / 2.0);
    let width = (size / 10.0).max(1.4);
    let lines = |points: &[(f32, f32)], strength: f32| {
        let stroke = Stroke::new(width, color.gamma_multiply(strength));
        p.add(Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), stroke));
    };
    for body in [
        [(-0.85, -0.25), (-0.5, -0.25), (-0.5, 0.25), (-0.85, 0.25)],
        [(-0.5, -0.25), (-0.1, -0.62), (-0.1, 0.62), (-0.5, 0.25)],
    ] {
        let points = body.into_iter().map(|(x, y)| at(x, y)).collect();
        p.add(Shape::convex_polygon(points, color, Stroke::new(size / 9.0, color)));
    }
    for (i, (x, bend, half)) in [(0.25, 0.13, 0.35), (0.56, 0.22, 0.62)].into_iter().enumerate() {
        let strength = (level * 2.4 - i as f32).clamp(0.0, 1.0) * (1.0 - muted);
        if strength > 0.01 {
            // Each wave comes out of the one before.
            let x = x - 0.2 * (1.0 - strength);
            lines(&[(x, -half * strength), (x + bend, 0.0), (x, half * strength)], strength);
        }
    }
    if muted > 0.01 {
        let half = 0.28 * muted;
        lines(&[(0.58 - half, -half), (0.58 + half, half)], muted);
        lines(&[(0.58 + half, -half), (0.58 - half, half)], muted);
    }
}

/// A leaf around `center`, pointing up and turned clockwise by `angle`.
pub fn leaf(p: &Painter, center: Pos2, length: f32, angle: f32, [dark, light]: [Color32; 2], opacity: f32) {
    const STEPS: usize = 14;
    if opacity <= 0.01 || length < 1.0 {
        return;
    }
    let (sin, cos) = angle.sin_cos();
    let place = |along: f32, across: f32| {
        let (x, y) = (across * length, (0.5 - along) * length);
        center + vec2(x * cos - y * sin, x * sin + y * cos)
    };
    let soft = 0.9 / length;
    let mut mesh = egui::Mesh::default();
    for i in 0..=STEPS {
        let along = i as f32 / STEPS as f32;
        let half = 0.15 * (std::f32::consts::PI * along.powf(0.78)).sin().max(0.0);
        let middle = -0.10 * along * (1.0 - along);
        let color = mix(dark, light, along).gamma_multiply(opacity.min(1.0));
        for (across, color) in
            [(-half - soft, Color32::TRANSPARENT), (-half, color), (half, color), (half + soft, Color32::TRANSPARENT)]
        {
            mesh.colored_vertex(place(along, middle + across), color);
        }
        if i > 0 {
            let row = 4 * i as u32;
            for k in 0..3 {
                mesh.add_triangle(row + k - 4, row + k - 3, row + k);
                mesh.add_triangle(row + k - 3, row + k, row + k + 1);
            }
        }
    }
    p.add(Shape::mesh(mesh));
}

/// The three leaves of the mark: offset, angle, length and colors, for a mark 124 high.
pub const MARK: [(f32, f32, f32, f32, [Color32; 2]); 3] = [
    (-34.0, 12.0, -0.19, 74.0, [rgb(0x9C3D16), rgb(0xD86C3F)]),
    (0.0, -14.0, 0.11, 124.0, [rgb(0xD05F33), rgb(0xF89C70)]),
    (42.0, 6.0, 0.39, 92.0, [rgb(0xEE9565), rgb(0xFFCBA6)]),
];

pub fn mark(p: &Painter, center: Pos2, height: f32, color: Option<Color32>) {
    let scale = height / 124.0;
    for (dx, dy, angle, length, colors) in MARK {
        let colors = color.map_or(colors, |color| [color; 2]);
        leaf(p, pos2(center.x + dx * scale, center.y + dy * scale), length * scale, angle, colors, 1.0);
    }
}
