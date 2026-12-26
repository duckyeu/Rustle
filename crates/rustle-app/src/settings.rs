//! What the listener chose, and the page to change it.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Id, Pos2, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
    pos2, vec2,
};
use rustle_core::tuning::{BANDS, Loudness, MOST_CROSSFADE, MOST_GAIN, Quality, Tuning};
use rustle_spotify::Account;
use serde::{Deserialize, Serialize};

use crate::anim::{self, arrive};
use crate::app::{Action, App};
use crate::theme::{self as t, bold, line, regular};
use crate::ui::{Actions, layer, press, scrolling, slider, text_button};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `None` until something is changed here. Until then Spotify's own choices apply.
    pub tuning: Option<Tuning>,
    /// From 0 to 1, and `None` before the first start.
    pub volume: Option<f32>,
    pub animations: bool,
    /// Off until the listener has read what is special about them.
    pub lyrics: bool,
    /// Shows how lyrics in other alphabets sound, in Latin letters.
    pub romanize: bool,
    /// The folders that are open in the library.
    pub folders: BTreeSet<Arc<str>>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { tuning: None, volume: None, animations: true, lyrics: false, romanize: false, folders: BTreeSet::new() }
    }
}

const FILE: &str = "settings.json";

impl Settings {
    pub fn load(folder: &Path) -> Self {
        std::fs::read(folder.join(FILE)).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
    }

    pub fn save(&self, folder: &Path) {
        let draft = folder.join("settings.part");
        if let Ok(text) = serde_json::to_vec_pretty(self)
            && std::fs::write(&draft, text).is_ok()
        {
            let _ = std::fs::rename(&draft, folder.join(FILE));
        }
    }
}

const QUALITIES: [(Quality, &str, &str); 5] = [
    (Quality::Auto, "Automatic", "Spotify picks what fits your connection."),
    (Quality::Normal, "Normal", "About 96 kbit/s. Uses the least data."),
    (Quality::High, "High", "About 160 kbit/s."),
    (Quality::VeryHigh, "Very high", "About 320 kbit/s. Hard to tell from the original."),
    (Quality::Lossless, "Lossless", "The original sound, if your plan includes it. Uses the most data."),
];

const PRESETS: [(&str, [f32; 6]); 6] = [
    ("Flat", [0.0; 6]),
    ("Bass boost", [6.0, 4.5, 1.0, 0.0, 0.0, 0.0]),
    ("Bright", [0.0, 0.0, 0.0, 1.0, 3.5, 5.5]),
    ("Voices", [-3.0, -1.0, 1.5, 4.0, 3.0, 0.0]),
    ("Lively", [5.0, 2.5, -1.0, 0.0, 2.5, 4.5]),
    ("Late night", [-4.0, -1.5, 0.5, 1.0, -1.0, -4.0]),
];

pub fn page(app: &App, ui: &mut Ui, rect: Rect, out: &mut Actions) {
    let area = egui::ScrollArea::vertical().id_salt("settings").auto_shrink(false).scroll_source(scrolling(app));
    area.show_viewport(ui, |ui, _| {
        let origin = ui.max_rect().min;
        let wide = (rect.width() - 48.0).min(760.0);
        let (left, tuning) = (
            origin.x + 24.0,
            app.settings.tuning.unwrap_or(Tuning { loudness: Loudness::Normal, ..Tuning::default() }),
        );
        line(ui.painter(), origin + vec2(24.0, 44.0), Align2::LEFT_CENTER, "Settings", bold(34.0), t::TEXT, wide);
        let mut y = origin.y + 84.0;
        let mut section = |ui: &mut Ui, index: usize, tall: f32, content: &mut dyn FnMut(&mut Ui, Rect)| {
            let come = arrive(ui, app.view_at, 0.05 * index as f32, app.reduced);
            let place = Rect::from_min_size(pos2(left, y + 22.0 * (1.0 - come)), vec2(wide, tall));
            let ui = &mut layer(ui, ("section", index), come);
            ui.painter().rect_filled(place, 14.0, Color32::WHITE.gamma_multiply(0.045));
            let near = ui.ctx().animate_bool_responsive(ui.scope_id().with("near"), ui.rect_contains_pointer(place));
            anim::light(ui, place, 14.0, 0.035 * near);
            content(ui, place.shrink2(vec2(20.0, 0.0)));
            y += tall + 12.0;
        };
        section(ui, 0, 146.0, &mut |ui, place| quality(app, ui, place, tuning, out));
        section(ui, 1, 330.0, &mut |ui, place| equalizer(app, ui, place, tuning, out));
        section(ui, 2, if tuning.same_loudness { 124.0 } else { 68.0 }, &mut |ui, place| {
            loudness(app, ui, place, tuning, out);
        });
        section(ui, 7, 108.0, &mut |ui, place| crossfade(ui, place, tuning, out));
        section(ui, 3, 68.0, &mut |ui, place| {
            let about = "Off also saves a little power. Rustle follows Windows if it has them off.";
            if switch(ui, place, "Animations", about, app.settings.animations) {
                out.push(Action::Animations(!app.settings.animations));
            }
        });
        section(ui, 4, 68.0, &mut |ui, place| {
            let about = "Opens minimized when you sign in to this PC.";
            if switch(ui, place, "Start with Windows", about, app.autostart) {
                out.push(Action::Autostart(!app.autostart));
            }
        });
        section(ui, 5, 68.0, &mut |ui, place| {
            let about = "From Spotify's own service, which it does not offer to independent apps.";
            if switch(ui, place, "Lyrics", about, app.settings.lyrics) {
                out.push(Action::Lyrics(!app.settings.lyrics));
            }
        });
        if app.account == Account::Online {
            section(ui, 6, 68.0, &mut |ui, place| {
                titles(ui, place, "Spotify account", "Signing out removes the saved sign-in from this PC.");
                let button = Rect::from_center_size(place.right_center() - vec2(42.0, 0.0), vec2(84.0, 32.0));
                if text_button(ui, button, "Sign out", false, 1.0) {
                    out.push(Action::SignOut);
                }
            });
        }
        let about = format!("Rustle {}. An independent app, not made by Spotify.", env!("CARGO_PKG_VERSION"));
        line(ui.painter(), pos2(left + 4.0, y + 12.0), Align2::LEFT_CENTER, &about, regular(12.5), t::MUTED, wide);
        ui.set_height(y - origin.y + 40.0);
    });
}

fn titles(ui: &Ui, place: Rect, title: &str, about: &str) {
    let at = place.left_top() + vec2(0.0, 25.0);
    let width = place.width() - 100.0;
    line(ui.painter(), at, Align2::LEFT_CENTER, title, bold(15.5), t::TEXT, width);
    line(ui.painter(), at + vec2(0.0, 21.0), Align2::LEFT_CENTER, about, regular(13.0), t::SECOND, width);
}

/// A title with a switch at the right end. Returns whether it was switched.
fn switch(ui: &Ui, place: Rect, title: &str, about: &str, on: bool) -> bool {
    titles(ui, place, title, about);
    let track = Rect::from_center_size(pos2(place.right() - 23.0, place.top() + 34.0), vec2(46.0, 26.0));
    let response = ui.interact(track, ui.scope_id().with(title), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, title));
    let part = ui.ctx().animate_bool_responsive(response.id.with("on"), on);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    let p = ui.painter();
    p.rect_filled(track, 9.0, t::mix(t::mix(t::ACTIVE, t::MUTED, 0.25 * lit), t::COPPER, part));
    let knob = pos2(track.left() + 13.0 + 20.0 * part, track.center().y);
    // Stretches a little on its way.
    let size = vec2(18.0 + 8.0 * (part * (1.0 - part) * 4.0), 18.0);
    p.rect_filled(Rect::from_center_size(knob, size), 6.0, t::mix(t::TEXT, t::ON_COPPER, part));
    if response.has_focus() {
        p.rect_stroke(track.expand(3.0), 11.0, Stroke::new(2.0, t::COPPER), StrokeKind::Inside);
    }
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn crossfade(ui: &Ui, place: Rect, tuning: Tuning, out: &mut Actions) {
    let seconds = tuning.crossfade.min(MOST_CROSSFADE);
    let about = match seconds {
        0 => "Off. Each song plays to its end.",
        _ => "Songs fade into each other. The last one of a list, or before the DJ talks, stops early.",
    };
    titles(ui, place, "Crossfade", about);
    let bar = Rect::from_min_max(place.min + vec2(0.0, 76.0), pos2(place.right() - 64.0, place.top() + 81.0));
    let part = f32::from(seconds) / f32::from(MOST_CROSSFADE);
    let mut shown = seconds;
    if let Some((part, _)) = slider(ui, bar, "Crossfade seconds", part) {
        shown = (part * f32::from(MOST_CROSSFADE)).round() as u8;
        if shown != seconds {
            out.push(Action::Tune(Tuning { crossfade: shown, ..tuning }));
        }
    }
    let text = if shown == 0 { "Off".to_owned() } else { format!("{shown} s") };
    let at = pos2(place.right(), bar.center().y);
    line(ui.painter(), at, Align2::RIGHT_CENTER, &text, bold(14.0), t::TEXT, 50.0);
}

/// Buttons in a row, of which one is chosen. Returns another one if it was pressed.
pub fn choice(app: &App, ui: &Ui, bar: Rect, what: &str, names: &[&str], chosen: usize) -> Option<usize> {
    ui.painter().rect_filled(bar, 10.0, t::WINDOW);
    let wide = bar.width() / names.len() as f32;
    let time = if app.reduced { 0.0 } else { 0.18 };
    let slide = ui.ctx().animate_value_with_time(Id::unique(what), chosen as f32 * wide, time);
    let marker = Rect::from_min_size(bar.min + vec2(slide, 0.0), vec2(wide, bar.height())).shrink(3.0);
    ui.painter().rect_filled(marker, 8.0, t::COPPER);
    let mut pressed = None;
    for (i, name) in names.iter().enumerate() {
        let part = Rect::from_min_size(bar.min + vec2(i as f32 * wide, 0.0), vec2(wide, bar.height()));
        let response = press(ui, part.shrink(3.0), (what, i), &format!("{name} {what}"), 8.0);
        let near = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
        let color = if i == chosen { t::ON_COPPER } else { t::mix(t::SECOND, t::TEXT, near) };
        line(ui.painter(), part.center(), Align2::CENTER_CENTER, name, bold(13.5), color, wide - 8.0);
        if response.clicked() && i != chosen {
            pressed = Some(i);
        }
    }
    pressed
}

fn loudness(app: &App, ui: &Ui, place: Rect, tuning: Tuning, out: &mut Actions) {
    const LEVELS: [Loudness; 3] = [Loudness::Quiet, Loudness::Normal, Loudness::Loud];
    let above = Rect::from_min_size(place.min, vec2(place.width(), 68.0));
    let about = match tuning.same_loudness {
        true => "Quiet and loud songs play at a similar volume. Loud is the loudest Spotify offers.",
        false => "Off. Songs play as loud as they were made.",
    };
    if switch(ui, above, "Same loudness", about, tuning.same_loudness) {
        out.push(Action::Tune(Tuning { same_loudness: !tuning.same_loudness, ..tuning }));
    }
    if tuning.same_loudness {
        let chosen = LEVELS.iter().position(|level| *level == tuning.loudness).unwrap_or(2);
        let bar = Rect::from_min_size(above.left_bottom(), vec2(place.width(), 40.0));
        if let Some(level) = choice(app, ui, bar, "loudness", &["Quiet", "Normal", "Loud"], chosen) {
            out.push(Action::Tune(Tuning { loudness: LEVELS[level], ..tuning }));
        }
    }
}

fn quality(app: &App, ui: &mut Ui, place: Rect, tuning: Tuning, out: &mut Actions) {
    let chosen = QUALITIES.iter().position(|(quality, ..)| *quality == tuning.quality).unwrap_or(0);
    titles(ui, place, "Sound quality", QUALITIES[chosen].2);
    let now = if app.quality.is_empty() { String::new() } else { format!("Now playing: {}", app.quality) };
    let corner = place.right_top() + vec2(0.0, 25.0);
    line(ui.painter(), corner, Align2::RIGHT_CENTER, &now, regular(12.5), t::APRICOT, 220.0);
    let bar = Rect::from_min_size(place.min + vec2(0.0, 64.0), vec2(place.width(), 40.0));
    let names = QUALITIES.map(|(_, name, _)| name);
    if let Some(quality) = choice(app, ui, bar, "quality", &names, chosen) {
        out.push(Action::Tune(Tuning { quality: QUALITIES[quality].0, ..tuning }));
    }
    let note = match app.settings.tuning {
        None => "Spotify's own settings apply until you change something here.",
        Some(_) if app.is_tuning() && app.is_shared() => "Saved. The change applies when you listen alone again.",
        Some(_) if app.is_tuning() => "Saved. The music plays on, and the change applies when you pause.",
        Some(_) => "In use. Songs you played before may keep their old quality for a while.",
    };
    let at = bar.left_bottom() + vec2(0.0, 20.0);
    let button = Rect::from_center_size(pos2(place.right() - 48.0, at.y), vec2(96.0, 26.0));
    let can_apply = app.is_tuning() && app.playing && !app.is_shared();
    if can_apply && text_button(ui, button, "Apply now", false, 1.0) {
        out.push(Action::TuneNow);
    }
    line(ui.painter(), at, Align2::LEFT_CENTER, note, regular(12.5), t::MUTED, place.width());
}

fn equalizer(app: &App, ui: &mut Ui, place: Rect, tuning: Tuning, out: &mut Actions) {
    if switch(ui, place, "Equalizer", "Spotify's own six bands. Drag them or pick a preset.", tuning.equalizer) {
        out.push(Action::Tune(Tuning { equalizer: !tuning.equalizer, ..tuning }));
    }
    let gains = tuning.gains();
    let mut x = place.left();
    for (name, bands) in PRESETS {
        let galley = ui.painter().layout_no_wrap(name.into(), regular(13.0), t::TEXT);
        let chip = Rect::from_min_size(pos2(x, place.top() + 66.0), vec2(galley.size().x + 24.0, 28.0));
        if chip.right() > place.right() {
            break;
        }
        x = chip.right() + 8.0;
        let response = press(ui, chip, name, name, 8.0);
        let on = ui.ctx().animate_bool_responsive(response.id.with("on"), tuning.equalizer && gains == bands);
        let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
        let ground = Color32::WHITE.gamma_multiply(0.07 + 0.08 * lit);
        ui.painter().rect_filled(chip, 8.0, t::mix(ground, t::COPPER, on));
        let color = t::mix(t::TEXT, t::ON_COPPER, on);
        line(ui.painter(), chip.center(), Align2::CENTER_CENTER, name, regular(13.0), color, chip.width());
        if response.clicked() {
            out.push(Action::Tune(Tuning { equalizer: true, bands, ..tuning }));
        }
    }

    let graph = Rect::from_min_max(place.min + vec2(44.0, 118.0), place.max - vec2(20.0, 46.0));
    let strength = 0.35 + 0.65 * ui.ctx().animate_bool_responsive(Id::unique("equalizer"), tuning.equalizer);
    let middle = graph.center().y;
    for (gain, text) in [(MOST_GAIN, "+12"), (0.0, "0 dB"), (-MOST_GAIN, "-12")] {
        let y = middle - gain / MOST_GAIN * graph.height() / 2.0;
        ui.painter().hline(graph.x_range(), y, Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.07)));
        line(ui.painter(), pos2(place.left(), y), Align2::LEFT_CENTER, text, regular(11.5), t::MUTED, 40.0);
    }
    let step = graph.width() / BANDS.len() as f32;
    let time = if app.reduced { 0.0 } else { 0.16 };
    let mut knobs = [Pos2::ZERO; 6];
    for i in 0..BANDS.len() {
        // Glides when a preset is chosen, and follows the pointer at once while dragged.
        let id = ui.scope_id().with(("band", i));
        let time = if ui.ctx().is_being_dragged(id) { 0.0 } else { time };
        let gain = ui.ctx().animate_value_with_time(id.with("gain"), gains[i], time);
        let x = graph.left() + (i as f32 + 0.5) * step;
        knobs[i] = pos2(x, middle - gain / MOST_GAIN * graph.height() / 2.0);
    }
    curve(ui, graph, &knobs, strength);
    for (i, name) in BANDS.into_iter().enumerate() {
        let id = ui.scope_id().with(("band", i));
        let lane = Rect::from_center_size(pos2(knobs[i].x, middle), vec2(step.min(56.0), graph.height() + 20.0));
        let response = ui.interact(lane, id, Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::slider(true, gains[i].into(), format!("{name} band")));
        let lit = ui.ctx().animate_bool_responsive(id.with("lit"), response.hovered() || response.dragged());
        let p = ui.painter();
        p.vline(knobs[i].x, graph.y_range(), Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.06 + 0.10 * lit)));
        let knob = Rect::from_center_size(knobs[i], Vec2::splat(15.0 + 5.0 * lit));
        p.rect_filled(knob, 6.0, t::mix(t::ACTIVE, t::mix(t::TEXT, t::APRICOT, lit), strength));
        if response.has_focus() {
            p.rect_stroke(knob.expand(3.0), 8.0, Stroke::new(2.0, t::COPPER), StrokeKind::Inside);
        }
        let label = if lit > 0.5 { format!("{:+.1} dB", gains[i]) } else { name.to_owned() };
        let at = pos2(knobs[i].x, graph.bottom() + 26.0);
        line(p, at, Align2::CENTER_CENTER, &label, regular(12.0), t::mix(t::MUTED, t::TEXT, lit), step);

        let mut wanted = gains[i];
        if let Some(at) = response.interact_pointer_pos() {
            wanted = (middle - at.y) / (graph.height() / 2.0) * MOST_GAIN;
        }
        if response.has_focus() {
            let filter = egui::EventFilter { vertical_arrows: true, ..Default::default() };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
            let up = ui.input(|input| input.num_presses(egui::Key::ArrowUp)) as f32;
            let down = ui.input(|input| input.num_presses(egui::Key::ArrowDown)) as f32;
            wanted += (up - down) * 0.5;
        }
        // Half decibels, so that zero is easy to hit.
        let wanted = ((wanted * 2.0).round() / 2.0).clamp(-MOST_GAIN, MOST_GAIN);
        if response.double_clicked() || wanted != gains[i] {
            let mut bands = gains;
            bands[i] = if response.double_clicked() { 0.0 } else { wanted };
            out.push(Action::Tune(Tuning { equalizer: true, bands, ..tuning }));
        }
        response.on_hover_cursor(CursorIcon::ResizeVertical);
    }
}

/// A smooth line through the knobs, with a soft fill towards zero.
fn curve(ui: &Ui, graph: Rect, knobs: &[Pos2; 6], strength: f32) {
    const COLUMNS: u32 = 96;
    let height = |x: f32| {
        let after = knobs.iter().position(|knob| knob.x >= x);
        match after {
            None => knobs[5].y,
            Some(0) => knobs[0].y,
            Some(i) => {
                let part = (x - knobs[i - 1].x) / (knobs[i].x - knobs[i - 1].x);
                let eased = part * part * (3.0 - 2.0 * part);
                knobs[i - 1].y + (knobs[i].y - knobs[i - 1].y) * eased
            }
        }
    };
    let mut fill = egui::Mesh::default();
    let mut points = Vec::new();
    let middle = graph.center().y;
    for i in 0..=COLUMNS {
        let x = graph.left() + graph.width() * i as f32 / COLUMNS as f32;
        let y = height(x);
        points.push(pos2(x, y));
        let far = (y - middle).abs() / (graph.height() / 2.0);
        fill.colored_vertex(pos2(x, y), t::COPPER.gamma_multiply((0.12 + 0.45 * far) * strength));
        fill.colored_vertex(pos2(x, middle), t::COPPER.gamma_multiply(0.05 * strength));
        if i > 0 {
            fill.add_triangle(2 * i - 2, 2 * i - 1, 2 * i);
            fill.add_triangle(2 * i - 1, 2 * i, 2 * i + 1);
        }
    }
    ui.painter().add(Shape::mesh(fill));
    ui.painter().add(Shape::line(points, Stroke::new(2.5, t::COPPER.gamma_multiply(strength))));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_restart_and_damage() {
        let folder = std::env::temp_dir().join(format!("rustle-settings-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(Settings::load(&folder), Settings::default());
        let tuning = Tuning { quality: Quality::Lossless, equalizer: true, bands: PRESETS[1].1, ..Tuning::default() };
        let settings = Settings {
            tuning: Some(tuning),
            volume: Some(0.3),
            animations: false,
            lyrics: true,
            romanize: true,
            folders: ["e".into()].into(),
        };
        settings.save(&folder);
        assert_eq!(Settings::load(&folder), settings);
        std::fs::write(folder.join(FILE), "{ half").unwrap();
        assert_eq!(Settings::load(&folder), Settings::default());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
