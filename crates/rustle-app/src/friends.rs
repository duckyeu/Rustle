//! The card for listening together: how to begin, who is there, and how to let others in.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, Id, Key, Modifiers, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};
use rustle_spotify::{Group, Member, Together};

use crate::anim::{self, appeared, ease_out, spring};
use crate::app::{Action, App, Busy};
use crate::profile;
use crate::qr::Code;
use crate::theme::{self as t, Icon, bold, line, regular};
use crate::ui::{Actions, icon_button, input_line, part, portrait, press, scrolling, shy_button, text_button};

const WIDE: f32 = 348.0;
const EDGE: f32 = 22.0;
const PERSON: f32 = 46.0;
/// More people than these are reached by scrolling.
const MOST: usize = 5;
const CODE: f32 = 172.0;
/// Room for the words and the button below the code.
const INVITE: f32 = 82.0;
const NOTE: &str = "Friends can use the normal Spotify app too, where this is called a Jam. Everybody needs Premium, \
                    and the others see your Spotify name and picture.";

/// The way to the card: an icon, or the faces of those who listen.
pub fn button(app: &App, ui: &Ui, right: Pos2, out: &mut Actions) {
    const LABEL: &str = "Listen together (Ctrl+J)";
    let Some(group) = &app.party.group else {
        if icon_button(ui, right - vec2(17.0, 0.0), 17.0, Icon::People, LABEL, app.party.is_open) {
            out.push(Action::Friends);
        }
        return;
    };
    const FACE: f32 = 26.0;
    const STEP: f32 = 17.0;
    let shown = group.members.len().min(3);
    let more = group.members.len() - shown;
    let wide = FACE + STEP * (shown.max(1) - 1) as f32 + if more > 0 { 24.0 } else { 0.0 };
    let rect = Rect::from_min_max(right - vec2(wide + 8.0, 17.0), right + vec2(0.0, 17.0));
    let response = press(ui, rect, "friends", LABEL, 12.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered() || app.party.is_open);
    ui.painter().rect_filled(rect, 12.0, t::HOVER.gamma_multiply(lit));
    let mut x = rect.left() + 4.0;
    for member in group.members.iter().take(shown) {
        let pop = pop(app, ui, Id::unique(("face", &*member.id)));
        let face = Rect::from_center_size(pos2(x + FACE / 2.0, right.y), Vec2::splat(FACE * pop));
        ui.painter().circle_filled(face.center(), face.width() / 2.0 + 2.0, t::WINDOW);
        portrait(app, ui, face, 13, Some((&member.name, &member.images)), out);
        x += STEP;
    }
    if more > 0 {
        let at = pos2(rect.right() - 6.0, right.y);
        line(ui.painter(), at, Align2::RIGHT_CENTER, &format!("+{more}"), bold(12.5), t::SECOND, 24.0);
    }
    if response.on_hover_text(LABEL).clicked() {
        out.push(Action::Friends);
    }
}

/// Grows from nothing when it is new on screen.
fn pop(app: &App, ui: &Ui, id: Id) -> f32 {
    let since = appeared(ui, id);
    if app.reduced || since > 1.2 {
        return 1.0;
    }
    ui.ctx().request_repaint();
    spring(since * 1.3).max(0.0)
}

/// The card, as long as it is open and a moment longer. `corner` is its upper right one.
pub fn draw(app: &mut App, ui: &Ui, corner: Pos2, out: &mut Actions) {
    let id = Id::unique("friends");
    let time = if app.reduced { 0.0 } else { 0.14 };
    let shown = ui.ctx().animate_bool_with_time(id.with("shown"), app.party.is_open, time);
    if shown <= 0.0 {
        return;
    }
    let since = appeared(ui, id.with("opened"));
    let bounce = if app.reduced || since > 1.2 { 1.0 } else { spring(since * 1.5) };
    let room = ui.ctx().content_rect().bottom() - corner.y - 8.0;
    let tall = ui.ctx().animate_value_with_time(
        id.with("tall"),
        height(app, rows(app, room)),
        if app.reduced { 0.0 } else { 0.22 },
    );
    let rect = Rect::from_min_size(corner - vec2(WIDE, 26.0 * (1.0 - bounce)), vec2(WIDE, tall));
    let area = egui::Area::new(id).order(egui::Order::Middle).fixed_pos(rect.min).constrain(false);
    area.show(ui.ctx(), |ui| {
        ui.set_opacity(shown);
        ui.allocate_rect(rect, egui::Sense::CLICK | egui::Sense::DRAG);
        ui.painter().add(ui.style().visuals.popup_shadow.as_shape(rect, 18));
        ui.painter().rect(rect, 18.0, t::MENU, Stroke::new(1.0, t::HOVER), StrokeKind::Inside);
        let ui = &mut part(ui, rect.shrink(1.0), "card");
        let inside = Rect::from_min_max(rect.min + vec2(EDGE, 0.0), pos2(rect.right() - EDGE, rect.bottom()));
        match app.party.group.clone() {
            Some(group) => people(app, ui, inside, &group, rows(app, room), out),
            None => welcome(app, ui, inside, out),
        }
    });
    if !app.party.is_open {
        return;
    }
    let outside = ui.input(|input| {
        let at = input.pointer.interact_pos();
        // The button in the top bar closes it by itself.
        input.pointer.any_pressed() && at.is_some_and(|at| !rect.contains(at) && at.y > corner.y - 8.0)
    });
    if outside || ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
        out.push(Action::Friends);
    }
}

/// How many people are seen at once, so that the button below them stays inside the window.
fn rows(app: &App, room: f32) -> usize {
    let most = app.party.group.as_ref().map_or(0, |group| group.members.len().min(MOST));
    (1..most).rev().find(|rows| height(app, rows + 1) <= room).map_or(most.min(1), |rows| rows + 1)
}

fn height(app: &App, rows: usize) -> f32 {
    let failed = if app.party.failed.is_some() { 44.0 } else { 0.0 };
    match &app.party.group {
        None => 408.0 + failed,
        Some(group) => {
            let code = if group.link.is_some() { CODE + INVITE } else { 0.0 };
            138.0 + code + PERSON * rows as f32 + failed
        }
    }
}

/// Text in several lines. Returns where it ends.
fn words(ui: &Ui, at: Pos2, text: &str, size: f32, color: Color32, width: f32) -> f32 {
    let galley = ui.painter().layout(text.to_owned(), regular(size), color, width);
    let end = at.y + galley.size().y;
    ui.painter().galley(at, galley, color);
    end
}

/// A button that says what is happening after it was pressed.
fn act(app: &App, ui: &Ui, rect: Rect, label: &str, busy: (Busy, &str), strong: bool) -> bool {
    if app.party.busy.is_none() {
        return text_button(ui, rect, label, strong, 1.0);
    }
    let is_this = app.party.busy == Some(busy.0);
    ui.painter().rect_filled(rect, 10.0, t::RAISED);
    let text = if is_this { busy.1 } else { label };
    let words = line(ui.painter(), rect.center(), Align2::CENTER_CENTER, text, bold(14.0), t::MUTED, rect.width());
    if is_this && rect.width() > 120.0 {
        let at = pos2(words.left() - 18.0, rect.center().y);
        anim::meter(ui.painter(), at, t::COPPER, ui.input(|input| input.time), !app.reduced);
        ui.ctx().request_repaint();
    }
    false
}

fn trouble(app: &App, ui: &Ui, place: Rect, y: f32) {
    if let Some(reason) = &app.party.failed {
        words(ui, pos2(place.left(), y), reason, 13.0, t::DANGER, place.width());
    }
}

fn welcome(app: &mut App, ui: &mut Ui, place: Rect, out: &mut Actions) {
    let top = place.top();
    waves(app, ui, Rect::from_min_size(pos2(place.left(), top + 20.0), vec2(place.width(), 104.0)));
    let middle = place.center().x;
    let title = pos2(middle, top + 146.0);
    line(ui.painter(), title, Align2::CENTER_CENTER, "Listen together", bold(20.0), t::TEXT, place.width());
    let about = "Hear the same songs at the same time.";
    line(ui.painter(), title + vec2(0.0, 25.0), Align2::CENTER_CENTER, about, regular(13.0), t::SECOND, place.width());
    let start = Rect::from_min_size(pos2(place.left(), top + 194.0), vec2(place.width(), 42.0));
    if act(app, ui, start, "Start a group", (Busy::Starting, "Starting ..."), true) {
        out.push(Action::Together(Together::Start));
    }
    let rule = start.bottom() + 24.0;
    let word = line(
        ui.painter(),
        pos2(middle, rule),
        Align2::CENTER_CENTER,
        "or join a friend",
        regular(12.5),
        t::MUTED,
        place.width(),
    );
    let stroke = Stroke::new(1.0, t::HOVER);
    ui.painter().hline(place.left()..=word.left() - 12.0, rule, stroke);
    ui.painter().hline(word.right() + 12.0..=place.right(), rule, stroke);

    let row = Rect::from_min_size(pos2(place.left(), rule + 22.0), vec2(place.width(), 40.0));
    let mut link = std::mem::take(&mut app.party.link);
    let field = Rect::from_min_max(row.min, pos2(row.right() - 84.0, row.bottom()));
    let response = input_line(ui, field, "friend link", &mut link, "Paste the link you got", Icon::Link);
    let entered = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    let join = Rect::from_min_max(pos2(row.right() - 76.0, row.top()), row.max);
    let label = if app.party.busy == Some(Busy::Joining) { "..." } else { "Join" };
    let pressed = act(app, ui, join, label, (Busy::Joining, "..."), !link.trim().is_empty());
    if (pressed || entered && app.party.busy.is_none()) && !link.trim().is_empty() {
        out.push(Action::Together(Together::Join(link.trim().to_owned())));
    }
    app.party.link = link;
    let mut y = row.bottom() + 16.0;
    if app.party.failed.is_some() {
        trouble(app, ui, place, y);
        y += 44.0;
    }
    words(ui, pos2(place.left(), y), NOTE, 12.0, t::MUTED, place.width());
}

/// Three listeners with the same sound around them.
fn waves(app: &App, ui: &Ui, rect: Rect) {
    let time = if app.reduced { 1.0 } else { ui.input(|input| input.time) };
    let p = ui.painter();
    let center = rect.center();
    anim::glow(p, center, 120.0, t::COPPER.gamma_multiply(0.22));
    for ring in 0..4 {
        let part = ((time * 0.22 + f64::from(ring) * 0.25) % 1.0) as f32;
        let color = t::COPPER.gamma_multiply(0.55 * (1.0 - part) * (part * 6.0).min(1.0));
        p.circle_stroke(center, 22.0 + 76.0 * part, Stroke::new(1.5, color));
    }
    let sway = |phase: f64| (time * 1.1 + phase).sin() as f32 * 3.0;
    let people = [(-62.0, 8.0, 34.0, 1.4, t::RUST), (62.0, 8.0, 34.0, 2.9, t::RUST), (0.0, 0.0, 46.0, 0.0, t::COPPER)];
    for (x, y, size, phase, color) in people {
        let at = center + vec2(x, y + sway(phase));
        p.circle_filled(at, size / 2.0 + 3.0, t::MENU);
        p.circle_filled(at, size / 2.0, color);
        if x == 0.0 {
            t::mark(p, at - vec2(1.0, 0.0), 25.0, Some(t::ON_COPPER));
        } else {
            t::icon(p, Icon::Person, at, size * 0.46, t::TEXT);
        }
    }
    if !app.reduced {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
}

fn people(app: &App, ui: &mut Ui, place: Rect, group: &Group, rows: usize, out: &mut Actions) {
    let host = group.members.iter().find(|member| member.host);
    let title = match host.filter(|_| !group.host) {
        Some(host) => format!("With {}", host.name),
        None => "Your group".into(),
    };
    let at = pos2(place.left(), place.top() + 34.0);
    line(ui.painter(), at, Align2::LEFT_CENTER, &title, bold(20.0), t::TEXT, place.width() - 70.0);
    let count = format!("{} of {}", group.members.len(), group.most.max(group.members.len()));
    line(ui.painter(), pos2(place.right(), at.y), Align2::RIGHT_CENTER, &count, regular(12.5), t::MUTED, 70.0);
    let mut y = place.top() + 62.0;
    if let Some(link) = &group.link {
        let card = Rect::from_min_size(pos2(place.center().x - CODE / 2.0, y), Vec2::splat(CODE));
        code(app, ui, card, link);
        let caption = pos2(place.center().x, card.bottom() + 17.0);
        let text = "Scan it with the Spotify app, or send the link";
        line(ui.painter(), caption, Align2::CENTER_CENTER, text, regular(12.5), t::SECOND, place.width());
        let copy = Rect::from_center_size(caption + vec2(0.0, 34.0), vec2(132.0, 34.0));
        if text_button(ui, copy, "Copy link", true, 1.0) {
            out.push(Action::Copy(link.to_string(), "Link copied. Send it to your friends."));
        }
        y = card.bottom() + INVITE;
    }
    let list = Rect::from_min_size(pos2(place.left(), y), vec2(place.width(), PERSON * MOST as f32));
    let list = list.with_max_y(y + PERSON * rows as f32);
    let mut inner = ui.new_child(UiBuilder::new().max_rect(list).id_salt("people"));
    inner.set_clip_rect(list.expand2(vec2(8.0, 0.0)).intersect(ui.clip_rect()));
    inner.spacing_mut().item_spacing.y = 0.0;
    let area = egui::ScrollArea::vertical().id_salt("people").auto_shrink(false).scroll_source(scrolling(app));
    area.show(&mut inner, |ui| {
        for member in &group.members {
            let (_, row) = ui.allocate_space(vec2(ui.available_width(), PERSON));
            person(app, &part(ui, row.expand2(vec2(8.0, 0.0)), &member.id), row, member, group.host, out);
        }
    });
    y = list.bottom() + 14.0;
    if app.party.failed.is_some() {
        trouble(app, ui, place, y);
        y += 44.0;
    }
    let label = if group.host { "End for everyone" } else { "Leave" };
    let leave = Rect::from_min_size(pos2(place.left(), y), vec2(place.width(), 40.0));
    if act(app, ui, leave, label, (Busy::Leaving, "One moment ..."), false) {
        out.push(Action::Together(Together::Leave));
    }
}

fn person(app: &App, ui: &Ui, row: Rect, member: &Member, can_remove: bool, out: &mut Actions) {
    let pop = pop(app, ui, Id::unique(("person", &*member.id)));
    let over = ui.rect_contains_pointer(row.expand2(vec2(8.0, 0.0)));
    let lit = ui.ctx().animate_bool_responsive(Id::unique(("person lit", &*member.id)), over);
    let ground = row.expand2(vec2(8.0, -2.0));
    ui.painter().rect_filled(ground, 10.0, Color32::WHITE.gamma_multiply(0.05 * lit));
    let center = pos2(row.left() + 17.0, row.center().y);
    let face = Rect::from_center_size(center, Vec2::splat(34.0 * pop));
    // Rustle knows sooner than Spotify that the listener has a new picture.
    match &app.profile {
        Some(_) if member.you => profile::face(app, ui, face, out),
        _ => portrait(app, ui, face, 17, Some((&member.name, &member.images)), out),
    }
    if member.host {
        // A small sign on the picture of the host.
        let sign = center + vec2(12.0, 12.0);
        ui.painter().circle_filled(sign, 7.5, t::MENU);
        ui.painter().circle_filled(sign, 6.0, t::COPPER);
        t::mark(ui.painter(), sign, 7.0, Some(t::ON_COPPER));
    }
    let slide = 14.0 * (1.0 - pop.min(1.0));
    let at = pos2(row.left() + 48.0 + slide, row.center().y);
    let what = match (member.host, member.you) {
        (true, true) => "You, the host",
        (true, false) => "Host",
        (false, true) => "You",
        (false, false) => "Listening",
    };
    let width = row.right() - at.x - 34.0;
    line(ui.painter(), at - vec2(0.0, 8.0), Align2::LEFT_CENTER, &member.name, bold(14.0), t::TEXT, width);
    line(ui.painter(), at + vec2(0.0, 9.5), Align2::LEFT_CENTER, what, regular(12.0), t::MUTED, width);
    if can_remove && !member.you {
        let at = pos2(row.right() - 14.0, row.center().y);
        if shy_button(ui, at, 11.0, Icon::Close, &format!("Remove {}", member.name), over) == Some(true) {
            out.push(Action::Together(Together::Remove(member.id.clone())));
        }
    }
}

/// The link as a code that a phone can scan. Builds up from the middle when it is new.
fn code(app: &App, ui: &Ui, card: Rect, link: &Arc<str>) {
    /// Everything about it that takes time to calculate.
    #[derive(Clone)]
    struct Kept(Arc<str>, Option<Arc<Code>>);
    let id = Id::unique("code");
    let kept = ui.data(|data| data.get_temp::<Kept>(id)).filter(|kept| kept.0 == *link);
    let kept = kept.unwrap_or_else(|| {
        let kept = Kept(link.clone(), Code::new(link).map(Arc::new));
        ui.data_mut(|data| data.insert_temp(id, kept.clone()));
        kept
    });
    let since = if app.reduced { 9.0 } else { appeared(ui, id.with(&**link)) };
    let grown = ease_out(since / 0.35);
    let paper = Rect::from_center_size(card.center(), card.size() * (0.86 + 0.14 * grown));
    ui.painter().rect_filled(paper, 16.0, t::TEXT.gamma_multiply(grown));
    let Some(code) = kept.1 else {
        return t::mark(ui.painter(), card.center(), 64.0, None);
    };
    // Four light squares all around are part of the code.
    let step = card.width() / (code.size + 7) as f32;
    let start = card.center() - Vec2::splat(step * code.size as f32 / 2.0);
    let half = code.size as f32 / 2.0;
    let mut mesh = egui::Mesh::default();
    for (x, y) in (0..code.size).flat_map(|y| (0..code.size).map(move |x| (x, y))) {
        if !code.is_dark(x, y) {
            continue;
        }
        let (dx, dy) = (x as f32 + 0.5 - half, y as f32 + 0.5 - half);
        let part = ease_out((since - 0.12 - 0.42 * dx.hypot(dy) / half) / 0.25);
        if part > 0.0 {
            let center = start + vec2(x as f32 + 0.5, y as f32 + 0.5) * step;
            // A little larger than its place, so that no light lines remain in between.
            let square = Rect::from_center_size(center, Vec2::splat(step * part + 0.3 * part));
            mesh.add_colored_rect(square, t::ON_COPPER);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
    if since < 1.0 {
        ui.ctx().request_repaint();
    }
}
