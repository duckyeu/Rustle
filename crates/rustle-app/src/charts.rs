//! Charts that grow when they appear and say more under the pointer. All of them count one
//! thing, so all of them use one color.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Order, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui,
    WidgetInfo, pos2, vec2,
};

use crate::anim::{ease_out, glide};
use crate::stats::{Column, spoken};
use crate::theme::{self as t, bold, line, regular};
use crate::ui::{arrived, into_view};

pub const INK: Color32 = Color32::from_rgb(0xD8, 0x70, 0x3F);
/// From little to much.
pub const STEPS: [Color32; 5] = [
    Color32::from_rgb(0x7A, 0x3B, 0x22),
    Color32::from_rgb(0xA0, 0x4C, 0x2A),
    Color32::from_rgb(0xC9, 0x6A, 0x42),
    Color32::from_rgb(0xEE, 0x94, 0x68),
    Color32::from_rgb(0xFF, 0xCB, 0xA6),
];
const GRID: Color32 = Color32::from_rgba_premultiplied(15, 15, 15, 15);
const EMPTY: Color32 = Color32::from_rgba_premultiplied(11, 11, 11, 11);
const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;

/// How a chart moves: for how many seconds it has been seen, and whether it may.
#[derive(Clone, Copy)]
pub struct Motion {
    pub since: f32,
    pub reduced: bool,
}

impl Motion {
    /// From 0 to 1, a little later for each part that follows.
    pub fn grown(self, ui: &Ui, delay: f32) -> f32 {
        let part = (self.since - delay) / 0.55;
        if self.reduced || part >= 1.0 {
            return 1.0;
        }
        ui.ctx().request_repaint();
        ease_out(part)
    }

    /// A number on its way to the one it should show.
    pub fn counted(self, ui: &Ui, id: impl egui::AsIdSalt, value: f64) -> f64 {
        let time = if self.reduced { 0.0 } else { 0.5 };
        let shown = ui.ctx().animate_value_with_time(Id::unique("counted").with(id), value as f32, time);
        // Exact once it is there: large numbers do not fit into a small float.
        let shown = if shown == value as f32 { value } else { f64::from(shown) };
        shown * f64::from(self.grown(ui, 0.05))
    }
}

/// What the pointer is on: the number first, then what it stands for.
pub fn tip(ui: &Ui, motion: Motion, at: Pos2, value: &str, about: &str) {
    let id = Id::unique("chart tip");
    let p = ui.ctx().layer_painter(egui::LayerId::new(Order::Tooltip, id));
    let value = p.layout_no_wrap(value.to_owned(), bold(14.5), t::TEXT);
    let about = p.layout_no_wrap(about.to_owned(), regular(12.5), t::SECOND);
    let size = vec2(value.size().x.max(about.size().x) + 24.0, value.size().y + about.size().y + 18.0);
    let window = ui.ctx().content_rect().shrink(8.0);
    let x = at.x.clamp(window.left() + size.x / 2.0, (window.right() - size.x / 2.0).max(window.left()));
    let y = if at.y - size.y - 10.0 < window.top() { at.y + 20.0 } else { at.y - size.y - 10.0 };
    let place = pos2(glide(ui, id.with("x"), x, motion.reduced), glide(ui, id.with("y"), y, motion.reduced));
    let rect = Rect::from_min_size(pos2(place.x - size.x / 2.0, place.y), size);
    p.add(ui.style().visuals.popup_shadow.as_shape(rect, 10));
    p.rect(rect, 10.0, t::MENU, Stroke::new(1.0, t::ACTIVE), StrokeKind::Inside);
    let below = rect.min + vec2(12.0, 9.0 + value.size().y);
    p.galley(rect.min + vec2(12.0, 8.0), value, t::TEXT);
    p.galley(below, about, t::SECOND);
}

/// Something in a chart that the pointer can be on.
fn target(ui: &Ui, rect: Rect, id: impl egui::AsIdSalt, label: String, sense: Sense) -> Response {
    let response = ui.interact(rect, ui.scope_id().with(id), sense);
    if arrived(ui, &response) {
        into_view(ui, rect);
    }
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &label));
    response
}

/// The distance of the lines behind a chart, so that there are a few of them at times that
/// are easy to read.
fn step(most: u64) -> u64 {
    const NICE: [u64; 14] = [1, 2, 5, 10, 15, 30, 60, 120, 180, 240, 360, 720, 1440, 2880];
    let fits = |minutes: &&u64| most <= **minutes * MINUTE * 4;
    NICE.iter().find(fits).map_or_else(|| most.div_ceil(4 * 24 * HOUR) * 24 * HOUR, |minutes| minutes * MINUTE)
}

fn songs(count: usize) -> String {
    format!("{count} song{}", if count == 1 { "" } else { "s" })
}

/// Time over time: one column for each day, week or month, and what is usual.
pub fn columns(ui: &Ui, place: Rect, columns: &[Column], motion: Motion) {
    let most = columns.iter().map(|column| column.ms).max().unwrap_or(0).max(MINUTE);
    let step = step(most);
    let top = most.div_ceil(step) * step;
    let all: u64 = columns.iter().map(|column| column.ms).sum();
    let usual = Some(all / columns.len().max(1) as u64).filter(|usual| columns.len() > 2 && *usual > 0);
    let end = if usual.is_some() { 58.0 } else { 0.0 };
    let plot = Rect::from_min_max(place.min + vec2(48.0, 16.0), place.max - vec2(end, 24.0));
    let height = |ms: u64| plot.height() * (ms as f64 / top as f64) as f32;
    let p = ui.painter();
    for i in 0..=top / step {
        let y = (plot.bottom() - height(i * step)).round();
        p.hline(plot.x_range(), y, Stroke::new(1.0, GRID));
        let text = if i == 0 { "0".to_owned() } else { spoken(i * step) };
        line(p, pos2(plot.left() - 10.0, y), Align2::RIGHT_CENTER, &text, regular(11.0), t::MUTED, 60.0);
    }
    let slot = plot.width() / columns.len().max(1) as f32;
    let wide = (slot - 2.0).min(24.0).min(slot * 0.72).max(1.5);
    let highest = columns.iter().position(|column| column.ms == most);
    for (i, column) in columns.iter().enumerate() {
        let x = plot.left() + slot * (i as f32 + 0.5);
        let lane = Rect::from_center_size(pos2(x, plot.center().y + 8.0), vec2(slot, plot.height() + 32.0));
        let label = format!("{}: {}, {}", column.name, spoken(column.ms), songs(column.songs));
        let response = target(ui, lane, ("column", i), label, Sense::hover());
        let over = response.hovered();
        let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), over);
        let grown = motion.grown(ui, 0.30 * i as f32 / columns.len() as f32);
        let tall = height(column.ms) * grown;
        let tall = if column.ms > 0 { tall.max(2.0) } else { 0.0 };
        let bar = Rect::from_min_max(
            pos2(x - wide / 2.0 - lit, plot.bottom() - tall),
            pos2(x + wide / 2.0 + lit, plot.bottom()),
        );
        let round = 4.0_f32.min(wide / 2.0).min(tall) as u8;
        p.rect_filled(bar, CornerRadius { nw: round, ne: round, sw: 0, se: 0 }, t::mix(INK, t::APRICOT, lit));
        if highest == Some(i) && !over && column.songs > 0 {
            let at = pos2(x.clamp(plot.left() + 24.0, plot.right() - 24.0), bar.top() - 9.0);
            let color = t::SECOND.gamma_multiply(grown);
            line(p, at, Align2::CENTER_CENTER, &spoken(column.ms), regular(11.5), color, 90.0);
        }
        if !column.tick.is_empty() {
            let color = t::mix(t::MUTED, t::TEXT, lit);
            line(p, pos2(x, plot.bottom() + 15.0), Align2::CENTER_CENTER, &column.tick, regular(11.5), color, 60.0);
        }
        if over {
            tip(
                ui,
                motion,
                bar.center_top(),
                &spoken(column.ms),
                &format!("{}  ·  {}", column.name, songs(column.songs)),
            );
        }
    }
    if let Some(usual) = usual {
        let shown = motion.grown(ui, 0.3);
        let y = plot.bottom() - height(usual) * motion.grown(ui, 0.2);
        let ends = [pos2(plot.left(), y), pos2(plot.right() + 4.0, y)];
        let color = t::SECOND.gamma_multiply(0.75 * shown);
        p.extend(Shape::dashed_line(&ends, Stroke::new(1.5, color), 5.0, 5.0));
        let at = ends[1] + vec2(6.0, 0.0);
        let color = t::SECOND.gamma_multiply(shown);
        for (dy, text) in [(-7.0, "Average"), (7.0, &*spoken(usual))] {
            line(p, at + vec2(0.0, dy), Align2::LEFT_CENTER, text, regular(11.5), color, 56.0);
        }
    }
}

/// How high [`heat`] is at a width.
pub fn heat_height(width: f32) -> f32 {
    ((width - 40.0) / 24.0).min(24.0) * 7.0 + 46.0
}

/// When music plays: a square for each hour of each weekday, brighter with more of it.
pub fn heat(ui: &Ui, place: Rect, hours: &[[u64; 24]; 7], motion: Motion) {
    const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const LONG: [&str; 7] = ["Mondays", "Tuesdays", "Wednesdays", "Thursdays", "Fridays", "Saturdays", "Sundays"];
    let cell = ((place.width() - 40.0) / 24.0).min(24.0);
    let start = place.min + vec2(40.0, 0.0);
    let most = hours.iter().flatten().copied().max().unwrap_or(0).max(1);
    let p = ui.painter();
    for (day, row) in hours.iter().enumerate() {
        let y = start.y + cell * (day as f32 + 0.5);
        line(p, pos2(place.left(), y), Align2::LEFT_CENTER, DAYS[day], regular(11.5), t::MUTED, 40.0);
        for (hour, &ms) in row.iter().enumerate() {
            let center = pos2(start.x + cell * (hour as f32 + 0.5), y);
            let square = Rect::from_center_size(center, egui::Vec2::splat(cell));
            let about = format!("{}, {hour}:00 to {}:00", LONG[day], hour + 1);
            let response = target(ui, square, (day, hour), format!("{about}: {}", spoken(ms)), Sense::hover());
            let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
            // From the upper left to the lower right.
            let grown = motion.grown(ui, 0.012 * (day + hour) as f32);
            let level = (ms * 5).div_ceil(most).clamp(1, 5) as usize - 1;
            let color = if ms == 0 { EMPTY } else { STEPS[level] };
            let square = square.shrink(1.0 + (cell / 2.0 - 1.0) * (1.0 - grown)).expand(1.5 * lit);
            p.rect_filled(square, 3.5, color);
            if response.hovered() {
                p.rect_stroke(square, 3.5, Stroke::new(1.5, t::TEXT), StrokeKind::Inside);
                tip(ui, motion, square.center_top(), &spoken(ms), &about);
            }
        }
    }
    let y = start.y + cell * 7.0 + 12.0;
    for hour in [0, 6, 12, 18] {
        let x = start.x + cell * hour as f32 + 1.0;
        line(p, pos2(x, y), Align2::LEFT_CENTER, &format!("{hour}:00"), regular(11.5), t::MUTED, 50.0);
    }
    let end = start.x + cell * 24.0;
    let more = line(p, pos2(end - 1.0, y + 18.0), Align2::RIGHT_CENTER, "More", regular(11.5), t::MUTED, 50.0);
    for (i, color) in STEPS.into_iter().enumerate() {
        let center = pos2(more.left() - 14.0 - 14.0 * (4 - i) as f32, y + 18.0);
        p.rect_filled(Rect::from_center_size(center, vec2(12.0, 12.0)), 3.0, color);
    }
    let left = pos2(more.left() - 84.0, y + 18.0);
    line(p, left, Align2::RIGHT_CENTER, "Less", regular(11.5), t::MUTED, 50.0);
}

/// One entry of [`bars`].
pub struct Entry<'a> {
    pub name: &'a str,
    pub value: String,
    /// Compared with the largest one.
    pub part: f32,
}

pub const BAR: f32 = 38.0;

/// A list with a bar below each name. Returns the entry that was clicked. `menu` can add what
/// else can be done with an entry.
pub fn bars<'a>(
    ui: &Ui,
    place: Rect,
    entries: impl Iterator<Item = Entry<'a>>,
    motion: Motion,
    mut menu: impl FnMut(usize, &Response, Rect),
) -> Option<usize> {
    let mut clicked = None;
    let p = ui.painter();
    for (i, entry) in entries.enumerate() {
        let row = Rect::from_min_size(place.min + vec2(0.0, BAR * i as f32), vec2(place.width(), BAR));
        let label = format!("{}: {}", entry.name, entry.value);
        let response = target(ui, row, ("bar", i), label, Sense::click());
        let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered() || response.has_focus());
        let grown = motion.grown(ui, 0.05 * i as f32);
        p.rect_filled(row.expand2(vec2(10.0, -1.0)), 9.0, Color32::WHITE.gamma_multiply(0.05 * lit));
        let y = row.top() + 13.0;
        let value = line(p, pos2(row.right(), y), Align2::RIGHT_CENTER, &entry.value, regular(12.5), t::SECOND, 110.0);
        let room = value.left() - row.left() - 12.0;
        line(p, pos2(row.left(), y), Align2::LEFT_CENTER, entry.name, regular(13.5), t::TEXT, room);
        let wide = (row.width() * entry.part * grown).max(3.0);
        let bar = Rect::from_min_size(pos2(row.left(), y + 11.0), vec2(wide, 6.0));
        let round = CornerRadius { nw: 0, sw: 0, ne: 3, se: 3 };
        p.rect_filled(bar, round, t::mix(INK, t::APRICOT, lit));
        menu(i, &response, row);
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// Counted things side by side, each with its number. Returns the one that was clicked.
/// `leads` says which of them have a page behind them.
pub fn counts(
    ui: &Ui,
    place: Rect,
    entries: &[(String, usize)],
    unit: &str,
    motion: Motion,
    leads: impl Fn(usize) -> bool,
) -> Option<usize> {
    let most = entries.iter().map(|(_, count)| *count).max().unwrap_or(0).max(1);
    let plot = Rect::from_min_max(place.min + vec2(0.0, 18.0), place.max - vec2(0.0, 24.0));
    let p = ui.painter();
    p.hline(plot.x_range(), plot.bottom(), Stroke::new(1.0, GRID));
    let slot = plot.width() / entries.len().max(1) as f32;
    let mut clicked = None;
    for (i, (name, count)) in entries.iter().enumerate() {
        let x = plot.left() + slot * (i as f32 + 0.5);
        let lane = Rect::from_center_size(pos2(x, place.center().y), vec2(slot, place.height()));
        let sense = if leads(i) { Sense::click() } else { Sense::hover() };
        let response = target(ui, lane, ("count", i), format!("{name}: {count} {unit}"), sense);
        let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered() || response.has_focus());
        let grown = motion.grown(ui, 0.05 * i as f32);
        let tall = plot.height() * *count as f32 / most as f32 * grown;
        let half = (slot * 0.36).min(12.0) + lit;
        let bar = Rect::from_min_max(pos2(x - half, plot.bottom() - tall), pos2(x + half, plot.bottom()));
        let round = 4.0_f32.min(tall) as u8;
        p.rect_filled(bar, CornerRadius { nw: round, ne: round, sw: 0, se: 0 }, t::mix(INK, t::APRICOT, lit));
        if *count > 0 {
            let color = t::mix(t::SECOND, t::TEXT, lit).gamma_multiply(grown);
            line(p, pos2(x, bar.top() - 9.0), Align2::CENTER_CENTER, &count.to_string(), regular(11.5), color, slot);
        }
        let color = t::mix(t::MUTED, t::TEXT, lit);
        line(p, pos2(x, plot.bottom() + 15.0), Align2::CENTER_CENTER, name, regular(11.5), color, slot + 6.0);
        if sense.senses_click() && response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// A line that grows over the years. `point` says what is under the pointer.
pub fn area(
    ui: &Ui,
    place: Rect,
    points: &[(i64, usize)],
    ticks: &[(i64, String)],
    motion: Motion,
    point: impl Fn(i64, usize) -> [String; 2],
) {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return };
    let plot = Rect::from_min_max(place.min + vec2(0.0, 22.0), place.max - vec2(0.0, 24.0));
    let span = (last.0 - first.0).max(1) as f32;
    let most = last.1.max(1) as f32;
    // The line is drawn from left to right, as if time went by.
    let grown = motion.grown(ui, 0.0);
    let at = |(time, count): (i64, usize)| {
        let x = plot.left() + plot.width() * (time - first.0) as f32 / span;
        pos2(x, plot.bottom() - plot.height() * count as f32 / most)
    };
    let p = ui.painter();
    p.hline(plot.x_range(), plot.bottom(), Stroke::new(1.0, GRID));
    let mut free = f32::NEG_INFINITY;
    for (time, name) in ticks {
        let x = at((*time, 0)).x;
        if x < plot.left() || x < free || x > plot.right() - 16.0 {
            continue;
        }
        p.vline(x, plot.y_range(), Stroke::new(1.0, GRID));
        line(p, pos2(x + 4.0, plot.bottom() + 14.0), Align2::LEFT_CENTER, name, regular(11.5), t::MUTED, 60.0);
        free = x + 52.0;
    }
    let shown: Vec<Pos2> = points
        .iter()
        .map(|point| at(*point))
        .take_while(|at| at.x <= plot.left() + plot.width() * grown + 0.5)
        .collect();
    let mut fill = egui::Mesh::default();
    for (i, at) in (0_u32..).zip(&shown) {
        fill.colored_vertex(*at, INK.gamma_multiply(0.22));
        fill.colored_vertex(pos2(at.x, plot.bottom()), INK.gamma_multiply(0.04));
        if i > 0 {
            fill.add_triangle(2 * i - 2, 2 * i - 1, 2 * i);
            fill.add_triangle(2 * i - 1, 2 * i, 2 * i + 1);
        }
    }
    p.add(Shape::mesh(fill));
    p.add(Shape::line(shown, Stroke::new(2.0, INK)));

    let label = format!("{} at the end", songs(last.1));
    let response = target(ui, plot.expand2(vec2(0.0, 10.0)), "line", label, Sense::hover());
    let dot = |center: Pos2| {
        p.circle_filled(center, 6.0, t::PANEL);
        p.circle_filled(center, 4.0, INK);
    };
    let Some(pointer) = response.hover_pos() else {
        if grown >= 1.0 {
            let end = at(*last);
            dot(end);
            line(p, end - vec2(12.0, 1.0), Align2::RIGHT_CENTER, &last.1.to_string(), bold(12.5), t::TEXT, 80.0);
        }
        return;
    };
    let near =
        |a: &&(i64, usize), b: &&(i64, usize)| (at(**a).x - pointer.x).abs().total_cmp(&(at(**b).x - pointer.x).abs());
    if let Some(&(time, count)) = points.iter().min_by(near) {
        let here = at((time, count));
        p.vline(here.x, plot.y_range(), Stroke::new(1.0, t::MUTED));
        dot(here);
        let [value, about] = point(time, count);
        tip(ui, motion, here, &value, &about);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_behind_a_chart_are_at_round_times() {
        for (minutes, wanted) in
            [(1, 1), (4, 1), (5, 2), (42, 15), (61, 30), (130, 60), (500, 180), (1441, 720), (30_000, 8640)]
        {
            let step = step(minutes * MINUTE);
            assert_eq!(step / MINUTE, wanted, "{minutes} minutes");
            assert!((1..=4).contains(&(minutes * MINUTE).div_ceil(step)));
        }
    }
}
