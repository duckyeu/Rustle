//! Draws the window. Reads the app and collects what the listener wants to do.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::scroll_area::ScrollSource;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Key, Modifiers, PointerButton, Pos2, Rect, Response, Role, Sense, Shape,
    Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use rustle_core::{ArtistRef, Folder, Image, Kind, Length, Playlist, ReleaseDate, Track, Uri};
use rustle_motion::{GUST_LEAVES, RIBBONS, SwooshFrame};
use rustle_spotify::{Account, Change, Source};

use crate::anim::{self, arrive};
use crate::app::{Action, App, CoverState, Dragged, Order, Page, Place, View, picture};
use crate::browse::{self, Card};
use crate::dialog::{self, Dialog};
use crate::menu::Menu;
use crate::queue::Repeat;
use crate::theme::{self as t, Icon, bold, line, regular};
use crate::whirl::{self, Show};
use crate::{flight, friends, lyrics, settings, statistics};

const TOP: f32 = 56.0;
const PLAYER: f32 = 88.0;
const GAP: f32 = 8.0;
const LIBRARY: f32 = 264.0;
const PANEL: f32 = 296.0;
const ROW: f32 = 56.0;
const HEADER: f32 = 246.0;
pub const CARD: f32 = 156.0;
const RIBBON: [Color32; RIBBONS] = [t::RUST, t::COPPER, t::APRICOT];

pub type Actions = Vec<Action>;

/// Panels let some of the light behind them through.
const GLASS: Color32 = Color32::from_rgba_premultiplied(21, 18, 16, 206);

pub fn draw(app: &mut App, ui: &mut Ui) {
    let mut out = Vec::new();
    let full = ui.max_rect();
    anim::keep_still(ui, app.reduced);
    if app.reduced {
        app.show = Show::Over;
    }
    let whirl = app.show.step(ui.input(|input| input.stable_dt));
    // Everything is a little smaller while it settles. The background still fills the window.
    let ground = whirl.map_or(full, |whirl| full.scale_from_center(1.0 / whirl.scale()));
    ui.set_clip_rect(ground);
    ui.painter().rect_filled(ground, 0.0, t::WINDOW);
    let time = ui.input(|input| input.time);
    let top = Rect::from_min_size(full.min, vec2(full.width(), TOP));
    let player = Rect::from_min_max(pos2(full.left(), full.bottom() - PLAYER), full.max);
    backdrop(app, ui, ground, time);
    let middle = Rect::from_min_max(pos2(full.left() + GAP, top.bottom()), pos2(full.right() - GAP, player.top()));

    keys(app, ui, &mut out);
    let singing = *app.view() == View::Lyrics;
    if app.immersed && !singing {
        out.push(Action::Immerse(false));
    }
    // Everything but the lyrics slides out of the window.
    let time_of = |time: f32| if app.reduced { 0.0 } else { time };
    let immersed = ui.ctx().animate_bool_with_time(Id::unique("immersed"), app.immersed, time_of(0.4));
    let immersed = anim::ease_out(immersed);
    let left = Rect::from_min_size(middle.min, vec2(LIBRARY, middle.height()));
    let left = left.translate(vec2(-(LIBRARY + 2.0 * GAP) * immersed, 0.0));
    if immersed < 0.99 {
        top_bar(app, ui, top.translate(vec2(0.0, -TOP * immersed)), &mut out);
        library(app, ui, left, &mut out);
    }
    let show_panel = app.panel && full.width() > 980.0 && !singing;
    let wide = ui.ctx().animate_bool_with_time(Id::unique("panel"), show_panel, if app.reduced { 0.0 } else { 0.18 });
    let right = middle.right() + GAP * immersed - (PANEL + GAP) * wide;
    let above = middle.top() - TOP * immersed;
    let page = Rect::from_min_max(pos2((left.right() + GAP).max(full.left()), above), pos2(right, middle.bottom()));
    main_panel(app, ui, page, time, &mut out);
    browse::second_click(ui, page, &mut out);
    if wide > 0.01 {
        let rect = Rect::from_min_size(pos2(right + GAP, middle.top()), vec2(PANEL, middle.height()));
        now_playing(app, ui, rect, time, &mut out);
    }
    let button = pos2(player.right() - 304.0, player.center().y);
    let frame = app.dj.swoosh.frame(time);
    if frame.is_visible() {
        let stage = Rect::from_min_max(top.left_bottom(), player.right_top());
        dj_stage(app, ui, stage, &frame, time, &mut out);
    }
    player_bar(app, ui, player, button, &frame, &mut out);
    friends::draw(app, ui, pos2(full.right() - 16.0, top.bottom() + 2.0), &mut out);
    toast(app, ui, player);
    said(app, ui, player);
    dialog::draw(app, ui, &mut out);
    dragged(app, ui);
    for action in &out {
        if let Action::Add(track) = action
            && !app.reduced
        {
            flight::to_queue(ui, &track.album.images);
        }
    }
    flight::draw(app, ui, queue_place(player));
    if let Some(whirl) = whirl {
        whirl::draw(ui, full, whirl);
    }

    if app.dj.swoosh.is_moving(time) || app.dj.speaking.is_some() {
        ui.ctx().request_repaint();
    } else {
        // Scenery moves at half speed, and rests while another program is in front.
        let watched = ui.input(|input| input.focused) && !app.reduced;
        let scenery = matches!(app.view(), View::Home | View::Discover);
        if watched && (app.playing || scenery) {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        } else if app.playing {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }
    let origin = (button.x - full.left()) / full.width();
    for action in out {
        app.act(action, time, origin);
        ui.ctx().request_repaint();
    }
}

fn keys(app: &mut App, ui: &Ui, out: &mut Actions) {
    if app.dialog.is_some() {
        return;
    }
    if ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::Comma)) {
        out.push(Action::Toggle(View::Settings));
    }
    let free = ui.memory(|memory| memory.focused().is_none());
    let pressed = |modifiers, key| ui.input_mut(|input| input.consume_key(modifiers, key));
    let with_control = [
        (Key::ArrowRight, Action::Next),
        (Key::ArrowLeft, Action::Previous),
        (Key::ArrowUp, Action::Volume(app.volume + 0.05)),
        (Key::ArrowDown, Action::Volume(app.volume - 0.05)),
        (Key::S, Action::Shuffle),
        (Key::R, Action::Repeat),
        (Key::D, Action::Dj),
        (Key::J, Action::Friends),
    ];
    if pressed(Modifiers::COMMAND, Key::K) || pressed(Modifiers::COMMAND, Key::L) {
        app.focus_search = true;
    }
    // The two buttons at the side of a mouse do the same as in a browser.
    let side = |button| ui.input(|input| input.pointer.button_pressed(button));
    if pressed(Modifiers::ALT, Key::ArrowLeft) || side(PointerButton::Extra1) {
        out.push(Action::Back);
    }
    if pressed(Modifiers::ALT, Key::ArrowRight) || side(PointerButton::Extra2) {
        out.push(Action::Forward);
    }
    if !free {
        return;
    }
    out.extend(with_control.into_iter().filter(|(key, _)| pressed(Modifiers::COMMAND, *key)).map(|(_, action)| action));
    if pressed(Modifiers::NONE, Key::Space) {
        out.push(Action::PlayPause);
    }
    if pressed(Modifiers::NONE, Key::M) {
        out.push(Action::Mute);
    }
    if pressed(Modifiers::ALT | Modifiers::SHIFT, Key::B)
        && let Some(track) = app.queue.current()
    {
        out.push(Action::Like(track.clone()));
    }
    if *app.view() == View::Lyrics && pressed(Modifiers::NONE, Key::F11) {
        out.push(Action::Immerse(!app.immersed));
    }
    // Escape closes what is on top, and only that.
    if app.party.is_open || egui::Popup::is_any_open(ui.ctx()) {
        return;
    }
    let overlaid = matches!(app.view(), View::Settings | View::Lyrics);
    if app.dj.swoosh.is_open() && pressed(Modifiers::NONE, Key::Escape) {
        out.push(Action::Dj);
    } else if app.immersed && pressed(Modifiers::NONE, Key::Escape) {
        out.push(Action::Immerse(false));
    } else if overlaid && pressed(Modifiers::NONE, Key::Escape) {
        out.push(Action::Toggle(app.view().clone()));
    }
}

pub fn part(ui: &mut Ui, rect: Rect, name: &str) -> Ui {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(name));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child
}

/// The same place once more, to draw something with its own opacity.
pub fn layer(ui: &mut Ui, name: impl egui::AsIdSalt, opacity: f32) -> Ui {
    let mut child = ui.new_child(UiBuilder::new().max_rect(ui.max_rect()).id_salt(name));
    child.multiply_opacity(opacity);
    child
}

/// The color of the music that is playing, gliding from song to song.
pub fn tint(app: &App, ui: &Ui) -> Color32 {
    let cover = app.queue.current().and_then(|track| {
        track.album.images.iter().find_map(|image| match app.covers.get(&image.url) {
            Some(CoverState::Ready(_, color, _)) => Some(*color),
            _ => None,
        })
    });
    let [r, g, b, _] = cover.unwrap_or(t::RUST).to_array();
    let glide = |name: &str, value: u8| {
        let time = if app.reduced { 0.0 } else { 1.2 };
        ui.ctx().animate_value_with_time(Id::unique(("tint", name)), f32::from(value), time) as u8
    };
    Color32::from_rgb(glide("r", r), glide("g", g), glide("b", b))
}

/// Slow lights behind the panels, in the color of the music.
fn backdrop(app: &App, ui: &Ui, full: Rect, time: f64) {
    let tint = tint(app, ui);
    let time = if app.reduced { 0.0 } else { time };
    let lights = [
        (0.12, 0.05, 0.55, 0.11, tint, 0.50),
        (0.90, 0.30, 0.50, 0.08, tint, 0.42),
        (0.45, 1.05, 0.60, 0.13, t::RUST, 0.40),
    ];
    for (x, y, size, speed, color, strength) in lights {
        let drift = vec2((time * speed).sin() as f32, (time * speed * 1.3 + 1.0).cos() as f32) * 0.06;
        let at = full.min + vec2((x + drift.x) * full.width(), (y + drift.y) * full.height());
        anim::glow(ui.painter(), at, size * full.width(), color.gamma_multiply(strength));
    }
}

/// Something that can be pressed, with a name for screen readers and a focus ring.
pub fn press(ui: &Ui, rect: Rect, id: impl egui::AsIdSalt, label: &str, radius: f32) -> Response {
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    if response.has_focus() {
        ui.painter().rect_stroke(rect, radius, Stroke::new(2.0, t::COPPER), StrokeKind::Inside);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn icon_button(ui: &Ui, center: Pos2, size: f32, icon: Icon, label: &str, on: bool) -> bool {
    let rect = Rect::from_center_size(center, Vec2::splat(size + 18.0));
    let response = press(ui, rect, label, label, 10.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    ui.painter().rect_filled(rect, 10.0, t::HOVER.gamma_multiply(lit));
    let color = if on { t::COPPER } else { t::mix(t::SECOND, t::TEXT, lit) };
    let down = if response.is_pointer_button_down_on() { 0.88 } else { 1.0 };
    // Each kind answers in its own way: arrows jump ahead, circles turn, others hop.
    let part = anim::reaction(ui, response.id, response.clicked(), icon as u32 * 2 + u32::from(on));
    let there_and_back = (part * std::f32::consts::PI).sin();
    let (mut push, mut angle, mut tall, mut hop) = (0.0, 0.0, 1.0, 0.0);
    match icon {
        Icon::Next | Icon::Forward => push = 5.0 * there_and_back,
        Icon::Previous | Icon::Back => push = -5.0 * there_and_back,
        // Looks the same after half a turn.
        Icon::Repeat | Icon::RepeatOne => angle = (anim::ease_out(part) - 1.0) * std::f32::consts::PI,
        Icon::Shuffle => tall = (anim::ease_out(part) * std::f32::consts::TAU).cos(),
        _ => hop = 0.22 * there_and_back,
    }
    let center = center + vec2(push, 0.0);
    t::turned(ui.painter(), icon, center, size * (down + hop), color, angle, tall);
    response.on_hover_text(label).clicked()
}

pub fn text_button(ui: &Ui, rect: Rect, label: &str, strong: bool, opacity: f32) -> bool {
    let response = press(ui, rect, label, label, 10.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    let (ground, color) = if strong {
        (t::mix(t::COPPER, t::APRICOT, lit), t::ON_COPPER)
    } else {
        (t::mix(t::RAISED, t::ACTIVE, lit), t::TEXT)
    };
    let down = if response.is_pointer_button_down_on() { 1.0 } else { 0.0 };
    let rect = rect.expand(1.5 * lit - 3.0 * down);
    let part = anim::reaction(ui, response.id, response.clicked(), 0);
    anim::ripple(ui, rect, 10.0, 14.0, if strong { t::APRICOT } else { t::SECOND }.gamma_multiply(opacity), part);
    ui.painter().rect_filled(rect, 10.0, ground.gamma_multiply(opacity));
    anim::light(ui, rect, 10.0, if strong { 0.30 } else { 0.10 } * lit * opacity);
    let color = color.gamma_multiply(opacity);
    line(ui.painter(), rect.center(), Align2::CENTER_CENTER, label, bold(14.0), color, rect.width() - 16.0);
    response.clicked()
}

/// A cover, always whole: other shapes than squares are fitted in, never cropped.
pub fn cover(app: &App, ui: &Ui, rect: Rect, images: &[Image], out: &mut Actions) {
    shaped_cover(app, ui, rect, if rect.width() < 100.0 { 4.0 } else { 8.0 }, images, out);
}

pub fn shaped_cover(app: &App, ui: &Ui, rect: Rect, radius: f32, images: &[Image], out: &mut Actions) {
    let empty = || {
        ui.painter().rect_filled(rect, radius, t::RAISED);
        t::mark(ui.painter(), rect.center(), rect.height() * 0.42, Some(t::ACTIVE));
    };
    if !ui.is_rect_visible(rect) {
        return;
    }
    let Some(url) = picture(images, rect.width() * ui.ctx().pixels_per_point()) else { return empty() };
    match app.covers.get(&url) {
        Some(CoverState::Ready(texture, _, at)) => {
            let come = arrive(ui, *at, 0.0, app.reduced);
            if come < 1.0 {
                empty();
            }
            let size = texture.resolution_vec2();
            let fitted = Rect::from_center_size(rect.center(), size * (rect.width() / size.max_elem()));
            let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            let shape = egui::epaint::RectShape::filled(
                fitted,
                CornerRadius::same(radius as u8),
                Color32::WHITE.gamma_multiply(come),
            );
            ui.painter().add(shape.with_texture(texture.id(), whole));
        }
        Some(CoverState::Missing) => empty(),
        Some(CoverState::Loading) => {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
            anim::waiting(ui.painter(), rect, radius, ui.input(|input| input.time));
        }
        None => {
            empty();
            out.push(Action::NeedCover(url));
        }
    }
}

/// A line to type in.
pub fn input_line(ui: &mut Ui, rect: Rect, id: &str, text: &mut String, hint: &str, icon: Icon) -> Response {
    let id = Id::unique(id);
    let focused = ui.memory(|memory| memory.has_focus(id));
    let lit = ui.ctx().animate_bool_responsive(id.with("lit"), focused);
    ui.painter().rect_filled(rect, 10.0, t::mix(t::RAISED, t::HOVER, lit));
    if lit > 0.01 {
        let edge = Stroke::new(1.5, t::COPPER.gamma_multiply(lit));
        ui.painter().rect_stroke(rect.expand(3.0 * (1.0 - lit)), 10.0, edge, StrokeKind::Inside);
    }
    let sign = pos2(rect.left() + 20.0, rect.center().y);
    t::icon(ui.painter(), icon, sign, 14.0 + 1.5 * lit, t::mix(t::MUTED, t::COPPER, lit));
    let inner = Rect::from_min_max(rect.min + vec2(38.0, 0.0), rect.max - vec2(10.0, 0.0));
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(regular(14.0))
        .align(egui::Align2::LEFT_CENTER)
        .hint_text(egui::RichText::new(hint).color(t::MUTED))
        .desired_width(inner.width());
    ui.put(inner, edit)
}

fn top_bar(app: &mut App, ui: &mut Ui, rect: Rect, out: &mut Actions) {
    let y = rect.center().y;
    t::mark(ui.painter(), pos2(rect.left() + 32.0, y), 28.0, None);
    line(ui.painter(), pos2(rect.left() + 54.0, y), Align2::LEFT_CENTER, "Rustle", bold(18.0), t::TEXT, 120.0);
    for (x, icon, label, forward, action) in
        [(296.0, Icon::Back, "Back", false, Action::Back), (332.0, Icon::Forward, "Forward", true, Action::Forward)]
    {
        let center = pos2(rect.left() + x, y);
        if !app.can_go(forward) {
            t::icon(ui.painter(), icon, center, 14.0, t::ACTIVE);
        } else if icon_button(ui, center, 14.0, icon, label, false) {
            out.push(action);
        }
    }
    let width = (rect.width() * 0.36).clamp(220.0, 460.0);
    let place = Rect::from_min_size(pos2(rect.left() + 364.0, y - 19.0), vec2(width, 38.0));
    let mut text = std::mem::take(&mut app.search);
    let hint = "Search songs and artists   (Ctrl+K)";
    let response = input_line(ui, place, "search", &mut text, hint, Icon::Search);
    if std::mem::take(&mut app.focus_search) {
        response.request_focus();
    }
    let words = text.trim().to_owned();
    if response.changed() && rustle_spotify::is_invite(&words) {
        out.push(Action::Invited(words.clone()));
    }
    // Waits for a short pause, so that not every letter becomes a request.
    let (typed_at, time) = (Id::unique("typed at"), ui.input(|input| input.time));
    if response.changed() {
        ui.data_mut(|data| data.insert_temp(typed_at, time));
        ui.ctx().request_repaint_after(Duration::from_millis(420));
    }
    let entered = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    let waited = ui.data(|data| data.get_temp::<f64>(typed_at)).is_some_and(|at| time - at >= 0.4);
    if entered || waited {
        ui.data_mut(|data| data.remove::<f64>(typed_at));
        if words.chars().count() >= 2 && !rustle_spotify::is_invite(&words) {
            out.push(Action::Open(View::Page(Source::Search(words))));
        }
    }
    app.search = text;
    let gear = match &app.account {
        Account::Online => 74.0,
        Account::SignedOut | Account::Failed(_) => 136.0,
        Account::InBrowser | Account::Connecting => 224.0,
    };
    let here = *app.view() == View::Settings;
    let label = if here { "Close settings (Ctrl+,)" } else { "Settings (Ctrl+,)" };
    if icon_button(ui, pos2(rect.right() - gear, y), 16.0, Icon::Tune, label, here) {
        out.push(Action::Toggle(View::Settings));
    }
    if app.account == Account::Online {
        friends::button(app, ui, pos2(rect.right() - gear - 22.0, y), out);
    }
    let (label, action) = match &app.account {
        Account::SignedOut | Account::Failed(_) => ("Sign in", Some(Action::SignIn)),
        Account::InBrowser => ("Waiting for the browser ...", None),
        Account::Connecting => ("Connecting ...", None),
        Account::Online => return account(app, ui, pos2(rect.right() - 34.0, y), out),
    };
    let place = Rect::from_min_size(pos2(rect.right() - 112.0, y - 17.0), vec2(96.0, 34.0));
    match action {
        Some(action) => {
            if text_button(ui, place, label, matches!(action, Action::SignIn), 1.0) {
                out.push(action);
            }
        }
        None => {
            line(ui.painter(), place.right_center(), Align2::RIGHT_CENTER, label, regular(13.0), t::SECOND, 200.0);
        }
    }
}

/// The picture of somebody, or the first letter of the name, or a plain icon.
pub fn portrait(app: &App, ui: &Ui, rect: Rect, radius: u8, who: Option<(&str, &[Image])>, out: &mut Actions) {
    if rect.width() < 2.0 {
        return; // Letters without a size are not possible.
    }
    let url = who.and_then(|(_, images)| picture(images, rect.width() * ui.ctx().pixels_per_point()));
    if let Some(CoverState::Ready(texture, _, at)) = url.as_ref().and_then(|url| app.covers.get(url)) {
        let come = arrive(ui, *at, 0.0, app.reduced);
        // The middle of the picture, if it is not square.
        let size = texture.resolution_vec2();
        let part = Rect::from_center_size(pos2(0.5, 0.5), Vec2::splat(size.min_elem()) / size);
        let color = Color32::WHITE.gamma_multiply(come);
        let shape = egui::epaint::RectShape::filled(rect, CornerRadius::same(radius), color);
        ui.painter().add(shape.with_texture(texture.id(), part));
        return;
    }
    if let Some(url) = url.filter(|url| !app.covers.contains_key(url)) {
        out.push(Action::NeedCover(url));
    }
    match who.and_then(|(name, _)| name.chars().next()) {
        Some(letter) => {
            ui.painter().rect_filled(rect, radius, t::RUST);
            let font = bold(rect.height() * 0.46);
            line(
                ui.painter(),
                rect.center(),
                Align2::CENTER_CENTER,
                &letter.to_uppercase().to_string(),
                font,
                t::TEXT,
                60.0,
            );
        }
        None => {
            ui.painter().rect_filled(rect, radius, t::RAISED);
            t::icon(ui.painter(), Icon::Person, rect.center(), rect.height() * 0.46, t::SECOND);
        }
    }
}

fn account(app: &App, ui: &Ui, center: Pos2, out: &mut Actions) {
    let rect = Rect::from_center_size(center, Vec2::splat(34.0));
    let response = press(ui, rect, "account", "Account", 11.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    ui.painter().rect_filled(rect.expand(2.5 * lit), 12.0, t::COPPER.gamma_multiply(lit));
    let you = app.profile.as_ref().map(|profile| (&*profile.name, &*profile.images));
    portrait(app, ui, rect, 10, you, out);
    egui::Popup::menu(&response).show(|ui| {
        let menu = Menu::begin(ui, 216.0);
        if let Some(profile) = &app.profile {
            let you = Some((&*profile.name, &*profile.images));
            let (_, place) = ui.allocate_space(vec2(210.0, 60.0));
            let art = Rect::from_center_size(place.left_center() + vec2(28.0, 0.0), Vec2::splat(44.0));
            portrait(app, ui, art, 12, you, out);
            let at = art.right_center() + vec2(12.0, 0.0);
            let name =
                line(ui.painter(), at - vec2(0.0, 9.0), Align2::LEFT_CENTER, &profile.name, bold(14.5), t::TEXT, 138.0);
            ui.interact(name, ui.scope_id().with("name"), Sense::hover())
                .widget_info(|| WidgetInfo::labeled(Role::Label, true, &profile.name));
            let about = match profile.followers {
                Some(1) => "1 follower".to_owned(),
                Some(count) => format!("{} followers", grouped(count)),
                None => "Spotify account".to_owned(),
            };
            line(ui.painter(), at + vec2(0.0, 11.0), Align2::LEFT_CENTER, &about, regular(12.5), t::SECOND, 138.0);
            menu.gap(ui);
        }
        if menu.item(ui, Icon::Tune, "Settings") {
            out.push(Action::Open(View::Settings));
        }
        if menu.danger(ui, Icon::Leave, "Sign out") {
            out.push(Action::SignOut);
        }
    });
}

fn library(app: &mut App, ui: &mut Ui, rect: Rect, out: &mut Actions) {
    ui.painter().rect_filled(rect, 14.0, GLASS);
    let mut ui = part(ui, rect, "library");
    let ui = &mut ui;
    let left = rect.left() + 8.0;
    let wide = rect.width() - 16.0;
    let links = [
        ("Home", Icon::Home, View::Home),
        ("Discover", Icon::Compass, View::Discover),
        ("Liked songs", Icon::Heart, View::Page(Source::Liked)),
        ("Albums", Icon::Disc, View::Albums),
        ("Statistics", Icon::Chart, View::Stats),
    ];
    let place_of = |i: usize| Rect::from_min_size(pos2(left, rect.top() + 8.0 + 42.0 * i as f32), vec2(wide, 40.0));
    // One marker that slides from link to link.
    let chosen = links.iter().position(|(_, _, view)| view == app.view());
    let shown = ui.ctx().animate_bool_responsive(Id::unique("link shown"), chosen.is_some());
    let memory = Id::unique("link");
    let to = chosen.or(ui.data(|data| data.get_temp(memory))).unwrap_or(0);
    ui.data_mut(|data| data.insert_temp(memory, to));
    let time = if app.reduced { 0.0 } else { 0.16 };
    let slide = ui.ctx().animate_value_with_time(memory.with("y"), 42.0 * to as f32, time);
    let marker = place_of(0).translate(vec2(0.0, slide));
    ui.painter().rect_filled(marker, 10.0, Color32::WHITE.gamma_multiply(0.09 * shown));
    let edge = Rect::from_min_size(marker.min + vec2(0.0, 11.0), vec2(3.0, 18.0));
    ui.painter().rect_filled(edge, 1.5, t::COPPER.gamma_multiply(shown));
    for (i, (name, icon, view)) in links.into_iter().enumerate() {
        let place = place_of(i);
        let near = ui.ctx().animate_bool_responsive(memory.with(i), ui.rect_contains_pointer(place));
        if entry(ui, place, name, false).clicked() {
            out.push(Action::Open(view));
        }
        let color = if chosen == Some(i) { t::COPPER } else { t::mix(t::SECOND, t::TEXT, near) };
        t::icon(ui.painter(), icon, place.left_center() + vec2(24.0, 0.0), 17.0 + 1.5 * near, color);
        let at = place.left_center() + vec2(48.0 + 3.0 * near, 0.0);
        line(ui.painter(), at, Align2::LEFT_CENTER, name, bold(14.5), t::TEXT, 180.0);
    }
    let last = place_of(4);

    let place = Rect::from_min_size(last.left_bottom() + vec2(0.0, 10.0), vec2(wide - 42.0, 34.0));
    let plus = pos2(place.right() + 25.0, place.center().y);
    if app.account == Account::Online && icon_button(ui, plus, 14.0, Icon::Plus, "New playlist", false) {
        out.push(Action::Ask(Dialog::Create { name: String::new(), songs: Vec::new() }));
    }
    let mut filter = std::mem::take(&mut app.filter);
    input_line(ui, place, "filter", &mut filter, "Filter playlists", Icon::Search);
    app.filter = filter;
    let wanted = app.filter.trim().to_lowercase();
    let shown: Vec<_> =
        app.playlists.iter().filter(|playlist| playlist.name.to_lowercase().contains(&wanted)).collect();
    let list = Rect::from_min_max(pos2(left, place.bottom() + 8.0), rect.max - vec2(8.0, 8.0));
    let mut inner = part(ui, list, "playlists");
    inner.spacing_mut().item_spacing = Vec2::ZERO;
    if shown.is_empty() {
        let text = if app.account == Account::Online { "No playlists here" } else { "Your playlists appear here" };
        line(
            inner.painter(),
            list.center_top() + vec2(0.0, 30.0),
            Align2::CENTER_CENTER,
            text,
            regular(13.0),
            t::MUTED,
            wide,
        );
    }
    let rows = shelves(&shown, &app.settings.folders, !wanted.is_empty());
    // A folder that opens, or a filter: what stays glides to its new place.
    let is_changing = anim::reaction(ui, Id::unique("shelves"), false, rows.len() as u32) < 1.0;
    let area = egui::ScrollArea::vertical().auto_shrink(false).scroll_source(scrolling(app));
    area.show_rows(&mut inner, ROW, rows.len(), |ui, visible| {
        for (i, row) in rows.iter().enumerate().skip(visible.start).take(visible.len()) {
            let (_, place) = ui.allocate_space(vec2(ui.available_width(), ROW));
            let id = match row {
                Shelved::Folder { folder, .. } => Id::unique(("shelved", &folder.id)),
                Shelved::List(playlist, _) => Id::unique(("shelved", playlist.uri)),
            };
            let (shift, shown) = moved(ui, id, i, ROW, is_changing, app.reduced);
            let (ui, place) = (&layer(ui, i, shown), place.translate(vec2(0.0, shift)));
            match row {
                Shelved::Folder { folder, depth, count, open } => {
                    shelved_folder(ui, place, folder, *depth, *count, *open, out);
                }
                Shelved::List(playlist, depth) => shelved_playlist(app, ui, place, playlist, *depth, out),
            }
        }
    });
}

/// How far a row still is from its place in a list that is changing, and how much of it is
/// there if it is new. At any other time nothing moves: a row that scrolls into view belongs
/// there, and the second copy of a song is taken for the first when that one leaves the view.
fn moved(ui: &Ui, id: Id, index: usize, tall: f32, is_changing: bool, reduced: bool) -> (f32, f32) {
    let y = index as f32 * tall;
    let shift = anim::glide(ui, id.with("y"), y, reduced || !is_changing) - y;
    let age = anim::appeared(ui, id.with("new"));
    if reduced || !is_changing || age > 0.3 {
        return (shift, 1.0);
    }
    ui.ctx().request_repaint();
    (shift, anim::ease_out(age / 0.3))
}

/// A row in the library.
#[derive(Debug, PartialEq)]
enum Shelved<'a> {
    Folder { folder: &'a Folder, depth: usize, count: usize, open: bool },
    List(&'a Playlist, usize),
}

/// The playlists in their folders. A search looks into all of them, so it shows none.
fn shelves<'a>(shown: &[&'a Playlist], unfolded: &BTreeSet<Arc<str>>, searching: bool) -> Vec<Shelved<'a>> {
    if searching {
        return shown.iter().map(|playlist| Shelved::List(playlist, 0)).collect();
    }
    let mut rows = Vec::with_capacity(shown.len());
    let mut before: &[Folder] = &[];
    for playlist in shown {
        let path = &playlist.folders[..];
        let same = path.iter().zip(before).take_while(|(a, b)| a == b).count();
        let visible = path.iter().take_while(|folder| unfolded.contains(&folder.id)).count();
        for (depth, folder) in path.iter().enumerate().take(visible + 1).skip(same) {
            let count = shown.iter().filter(|other| other.folders.contains(folder)).count();
            rows.push(Shelved::Folder { folder, depth, count, open: unfolded.contains(&folder.id) });
        }
        if visible == path.len() {
            rows.push(Shelved::List(playlist, path.len()));
        }
        before = path;
    }
    rows
}

const INDENT: f32 = 16.0;

fn shelved_folder(ui: &Ui, row: Rect, folder: &Folder, depth: usize, count: usize, open: bool, out: &mut Actions) {
    let row = row.with_min_x(row.left() + INDENT * depth as f32);
    let response = entry(ui, row, &folder.name, false);
    if response.clicked() {
        out.push(Action::Unfold(folder.id.clone()));
    }
    let turn = ui.ctx().animate_bool_responsive(response.id.with("open"), open);
    let art = Rect::from_min_size(row.min + vec2(8.0, 8.0), Vec2::splat(40.0));
    ui.painter().rect_filled(art, 8.0, t::RAISED);
    t::icon(ui.painter(), Icon::Folder, art.center(), 18.0, t::mix(t::SECOND, t::COPPER, turn));
    let (x, width) = (art.right() + 12.0, row.right() - art.right() - 44.0);
    let above = pos2(x, row.center().y - 9.0);
    line(ui.painter(), above, Align2::LEFT_CENTER, &folder.name, regular(14.5), t::TEXT, width);
    let about = format!("{count} playlist{}", if count == 1 { "" } else { "s" });
    let below = pos2(x, row.center().y + 10.0);
    line(ui.painter(), below, Align2::LEFT_CENTER, &about, regular(12.5), t::MUTED, width);
    // An arrow that turns from pointing right to pointing down.
    let (sin, cos) = (turn * std::f32::consts::FRAC_PI_2).sin_cos();
    let center = pos2(row.right() - 18.0, row.center().y);
    let at = |x: f32, y: f32| center + vec2(x * cos - y * sin, x * sin + y * cos);
    ui.painter().line(vec![at(-2.5, -5.0), at(2.5, 0.0), at(-2.5, 5.0)], Stroke::new(1.6, t::SECOND));
}

fn shelved_playlist(app: &App, ui: &Ui, row: Rect, playlist: &Playlist, depth: usize, out: &mut Actions) {
    let row = row.with_min_x(row.left() + INDENT * depth as f32);
    let source = Source::Item(playlist.uri);
    let view = View::Page(source.clone());
    let response = entry(ui, row, &playlist.name, *app.view() == view);
    let art = Rect::from_min_size(row.min + vec2(8.0, 8.0), Vec2::splat(40.0));
    if response.double_clicked() {
        out.push(Action::PlayAll(source));
    } else if response.clicked() {
        if *app.view() != view {
            flight::depart(ui, &source, &playlist.name, &playlist.images, art, 4.0);
        }
        out.push(Action::Open(view));
    }
    if playlist.editable && response.dnd_hover_payload::<Dragged>().is_some() {
        ui.painter().rect_filled(row, 10.0, t::COPPER.gamma_multiply(0.22));
        ui.painter().rect_stroke(row, 10.0, Stroke::new(1.5, t::COPPER), StrokeKind::Inside);
        if let Some(dragged) = response.dnd_release_payload::<Dragged>() {
            let songs = vec![dragged.track.uri];
            out.push(Action::Change(Change::Add { playlist: playlist.uri, songs, twice: false }));
        }
    }
    response.context_menu(|ui| playlist_menu(ui, playlist, out));
    cover(app, ui, art, &playlist.images, out);
    let near = ui.ctx().animate_bool_responsive(Id::unique(("near", playlist.uri)), ui.rect_contains_pointer(row));
    let x = art.right() + 12.0 + 3.0 * near;
    let width = row.right() - x - 8.0;
    let (above, below) = (pos2(x, row.center().y - 9.0), pos2(x, row.center().y + 10.0));
    line(ui.painter(), above, Align2::LEFT_CENTER, &playlist.name, regular(14.5), t::TEXT, width);
    let about = songs(playlist.total as usize);
    line(ui.painter(), below, Align2::LEFT_CENTER, &about, regular(12.5), t::MUTED, width);
}

/// The page behind the DJ stage must not move under the wheel.
pub fn scrolling(app: &App) -> ScrollSource {
    if app.dj.swoosh.is_open() { ScrollSource::NONE } else { ScrollSource::ALL }
}

/// The background of a row in the library.
fn entry(ui: &Ui, rect: Rect, label: &str, chosen: bool) -> Response {
    let response = press(ui, rect, label, label, 10.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    let ground = Color32::WHITE.gamma_multiply(if chosen { 0.10 } else { 0.045 * lit });
    ui.painter().rect_filled(rect, 10.0, ground);
    anim::light(ui, rect, 10.0, 0.07 * lit);
    response
}

fn main_panel(app: &App, ui: &mut Ui, rect: Rect, time: f64, out: &mut Actions) {
    if *app.view() != View::Lyrics {
        ui.painter().rect_filled(rect, 14.0, GLASS);
    }
    let come = arrive(ui, app.view_at, 0.0, app.reduced);
    // A new page glides in from the side it was opened from.
    let place = rect.translate(vec2(36.0 * app.view_from * (1.0 - come), 0.0));
    let mut ui = ui.new_child(UiBuilder::new().max_rect(place).id_salt("main"));
    ui.set_clip_rect(rect);
    ui.multiply_opacity(come);
    let rises = matches!(app.view(), View::Lyrics | View::Settings);
    let place = if rises { rect.translate(vec2(0.0, 90.0 * (1.0 - come))) } else { place };
    match (&app.account, app.view()) {
        (_, View::Settings) => settings::page(app, &mut ui, place, out),
        (_, View::Lyrics) => lyrics::page(app, &mut ui, place, time, out),
        (Account::SignedOut | Account::InBrowser | Account::Failed(_), _) if app.playlists.is_empty() => {
            welcome(app, &ui, rect, out);
        }
        (_, View::Home) => browse::home(app, &mut ui, place, time, out),
        (_, View::Albums) => browse::albums(app, &mut ui, place, out),
        (_, View::Stats) => statistics::page(app, &mut ui, place, out),
        (_, View::Discover) => browse::discover(app, &mut ui, place, time, out),
        (_, View::Page(source)) => page(app, &mut ui, place, source, time, out),
    }
    if rises && !app.reduced {
        let mut above = part(&mut ui, rect, "swoosh");
        above.set_opacity(1.0);
        anim::swoosh(&above, rect, app.view_at);
    }
}

fn welcome(app: &App, ui: &Ui, rect: Rect, out: &mut Actions) {
    let c = rect.center() - vec2(0.0, 40.0);
    let p = ui.painter();
    let float = if app.reduced { 0.0 } else { (ui.input(|input| input.time) * 1.1).sin() as f32 * 6.0 };
    anim::glow(p, c - vec2(0.0, 90.0), 210.0, t::COPPER.gamma_multiply(0.35));
    t::mark(p, c - vec2(0.0, 90.0 + float), 110.0, None);
    line(p, c + vec2(0.0, 10.0), Align2::CENTER_CENTER, "Welcome to Rustle", bold(30.0), t::TEXT, rect.width() - 40.0);
    let text = match &app.account {
        Account::Failed(reason) => reason,
        Account::InBrowser => "Finish signing in in your browser, then come back here.",
        _ => "Sign in with your Spotify Premium account to see your library.",
    };
    line(p, c + vec2(0.0, 46.0), Align2::CENTER_CENTER, text, regular(15.0), t::SECOND, rect.width() - 40.0);
    if app.account != Account::InBrowser {
        let button = Rect::from_center_size(c + vec2(0.0, 98.0), vec2(200.0, 44.0));
        if text_button(ui, button, "Sign in in the browser", true, 1.0) {
            out.push(Action::SignIn);
        }
    }
    let note = "Rustle never sees your password. It is an independent app and not made by Spotify.";
    line(p, c + vec2(0.0, 150.0), Align2::CENTER_CENTER, note, regular(12.5), t::MUTED, rect.width() - 40.0);
}

fn page(app: &App, ui: &mut Ui, rect: Rect, source: &Source, time: f64, out: &mut Actions) {
    let nothing = Page::default();
    let page = app.pages.get(source).unwrap_or(&nothing);
    let columns = (((rect.width() - 24.0) / (CARD + 28.0)) as usize).max(1);
    let songs = page.tracks.len() as f32 * ROW;
    let albums: Vec<Card> = page.albums.iter().filter_map(|album| Card::album(album)).collect();
    let artists: Vec<Card> = page.artists.iter().map(Card::artist).collect();
    let from = if matches!(source, Source::Search(_)) { "Albums with these songs" } else { "Albums and singles" };
    let shelves = [(from, albums), ("Similar artists", artists)];
    let area = egui::ScrollArea::vertical().id_salt(source).auto_shrink(false).scroll_source(scrolling(app));
    area.show_viewport(ui, |ui, view| {
        let origin = ui.max_rect().min;
        let scrolled = if app.reduced { 0.0 } else { view.top().max(0.0) };
        header(app, ui, Rect::from_min_size(origin, vec2(rect.width(), HEADER)), scrolled, source, page, out);
        let first = ((view.top() - HEADER) / ROW).max(0.0) as usize;
        let last = (((view.bottom() - HEADER) / ROW).ceil().max(0.0) as usize).min(page.tracks.len());
        let since = page.since.map_or(app.view_at, |at| at.max(app.view_at));
        let columns_of = Columns::new(source, rect.width() - 32.0);
        if !page.tracks.is_empty() {
            let at = origin + vec2(16.0, HEADER - 30.0);
            titles(ui, Rect::from_min_size(at, vec2(rect.width() - 32.0, 26.0)), &columns_of, source, page, out);
        }
        let is_changing = page.changed.is_some_and(|at| at.elapsed().as_secs_f32() < 0.5);
        let mut seen: HashMap<Uri, usize> = HashMap::new();
        for i in first..last.max(first) {
            let copy = seen.entry(page.tracks[i].uri).or_default();
            let id = Id::unique((source, page.tracks[i].uri, *copy));
            *copy += 1;
            let (shift, shown) = moved(ui, id, i, ROW, is_changing, app.reduced);
            let come = arrive(ui, since, 0.028 * (i - first).min(14) as f32, app.reduced);
            let at = origin + vec2(16.0, HEADER + i as f32 * ROW + shift + 18.0 * (1.0 - come));
            let place = Rect::from_min_size(at, vec2(rect.width() - 32.0, ROW));
            let ui = &mut layer(ui, ("song", i), come * shown);
            row(app, ui, place, &columns_of, source, i, &page.tracks[i], time, out);
        }
        reorder(app, ui, rect, origin.y + HEADER, source, page, out);
        let mut y = HEADER + songs;
        let wide = (rect.width() - 32.0) / columns as f32;
        for (title, cards) in shelves.iter().filter(|(_, cards)| !cards.is_empty()) {
            let at = origin + vec2(28.0, y + 34.0);
            line(ui.painter(), at, Align2::LEFT_CENTER, title, bold(20.0), t::TEXT, 400.0);
            y += 60.0;
            for (i, card) in cards.iter().enumerate() {
                let at = vec2(16.0 + (i % columns) as f32 * wide, y + (i / columns) as f32 * (browse::TALL + 6.0));
                let place = Rect::from_min_size(origin + at, vec2(CARD + 24.0, browse::TALL));
                browse::card(app, ui, place, card, i, out);
            }
            y += cards.len().div_ceil(columns) as f32 * (browse::TALL + 6.0);
        }
        ui.set_height(y + 24.0);
        let waiting = page.tracks.is_empty() && page.failed.is_none() && !page.complete;
        for i in 0..if waiting { 8 } else { 0 } {
            let at = origin + vec2(28.0, HEADER + 8.0 + i as f32 * ROW);
            let bar = |x: f32, y: f32, wide: f32, tall: f32| Rect::from_min_size(at + vec2(x, y), vec2(wide, tall));
            anim::waiting(ui.painter(), bar(24.0, 0.0, 40.0, 40.0), 4.0, time);
            anim::waiting(ui.painter(), bar(78.0, 5.0, 150.0 + 20.0 * (i % 3) as f32, 12.0), 5.0, time);
            anim::waiting(ui.painter(), bar(78.0, 25.0, 96.0 + 14.0 * (i % 4) as f32, 10.0), 5.0, time);
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
        stick(app, ui, rect, view.top(), source, page, out);
        if page.tracks.is_empty() && !waiting {
            let at = origin + vec2(rect.width() / 2.0, HEADER + 50.0);
            let text = match (&page.failed, page.complete, source) {
                (Some(reason), ..) => reason,
                (None, _, Source::Search(_)) => "Nothing found. Try fewer or other words.",
                (None, ..) => "There are no songs here yet.",
            };
            line(ui.painter(), at, Align2::CENTER_CENTER, text, regular(15.0), t::SECOND, rect.width() - 60.0);
            let again = Rect::from_center_size(at + vec2(0.0, 44.0), vec2(120.0, 38.0));
            if page.failed.is_some() && text_button(ui, again, "Try again", false, 1.0) {
                out.push(Action::Retry(source.clone()));
            }
        }
    });
}

/// How many copies of the same song come before this row.
fn copy_of(page: &Page, index: usize) -> (Uri, usize) {
    let uri = page.tracks[index].uri;
    (uri, page.tracks[..index].iter().filter(|other| other.uri == uri).count())
}

/// Moves a song within its playlist while it is dragged. `top` is where the first row begins.
fn reorder(app: &App, ui: &Ui, rect: Rect, top: f32, source: &Source, page: &Page, out: &mut Actions) {
    let Source::Item(list) = source else { return };
    let Some(dragged) = egui::DragAndDrop::payload::<Dragged>(ui.ctx()) else { return };
    let editable = app.playlist(*list).is_some_and(|playlist| playlist.editable);
    let Some(at) = ui.input(|input| input.pointer.latest_pos()).filter(|at| rect.contains(*at)) else { return };
    let Some((home, from)) = &dragged.from else { return };
    let from = *from;
    if !editable || home != source || page.tracks.get(from).is_none_or(|t| t.uri != dragged.track.uri) {
        return;
    }
    let to = (((at.y - top) / ROW).round().max(0.0) as usize).min(page.tracks.len());
    let y = top + to as f32 * ROW;
    ui.painter().hline(rect.shrink(20.0).x_range(), y, Stroke::new(2.5, t::COPPER));
    ui.painter().circle_filled(pos2(rect.left() + 20.0, y), 4.0, t::COPPER);
    let scroll =
        if at.y > rect.bottom() - 56.0 { -10.0 } else { 0.0 } + if at.y < rect.top() + 70.0 { 10.0 } else { 0.0 };
    if scroll != 0.0 {
        ui.scroll_with_delta(vec2(0.0, scroll));
        ui.ctx().request_repaint();
    }
    if ui.input(|input| input.pointer.any_released()) {
        egui::DragAndDrop::clear_payload(ui.ctx());
        if to != from && to != from + 1 {
            let after = to.checked_sub(1).map(|above| copy_of(page, above));
            out.push(Action::Change(Change::Move { playlist: *list, song: copy_of(page, from), after }));
        }
    }
}

/// The song under the pointer while it is dragged.
fn dragged(app: &App, ui: &Ui) {
    let Some(dragged) = egui::DragAndDrop::payload::<Dragged>(ui.ctx()) else { return };
    let Some(at) = ui.input(|input| input.pointer.latest_pos()) else { return };
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    let grown = if app.reduced { 1.0 } else { anim::spring(anim::appeared(ui, Id::unique("picked up")) * 2.0) };
    if (grown - 1.0).abs() > 0.002 {
        ui.ctx().request_repaint();
    }
    let p = ui.painter().clone().with_layer_id(egui::LayerId::new(egui::Order::Tooltip, Id::unique("dragged")));
    let name: String = dragged.track.name.chars().take(36).collect();
    let galley = p.layout_no_wrap(name, bold(13.5), t::ON_COPPER);
    let size = vec2(galley.size().x + 58.0, 38.0);
    // Hangs from the pointer, and swings to its size when it is picked up.
    let rect = Rect::from_min_size(at + vec2(14.0, 8.0), size * vec2(0.6 + 0.4 * grown, grown.max(0.1)));
    p.rect_filled(rect.translate(vec2(0.0, 5.0)).expand(3.0), 12.0, Color32::from_black_alpha(70));
    p.rect_filled(rect, 10.0, t::COPPER);
    let p = p.with_clip_rect(rect);
    let art = Rect::from_min_size(rect.min + vec2(5.0, 5.0), Vec2::splat(28.0));
    if !flight::paint(app, &p, art, 6.0, &dragged.track.album.images, 1.0) {
        t::mark(&p, art.center(), 18.0, Some(t::ON_COPPER));
    }
    p.galley(pos2(art.right() + 10.0, rect.top() + (38.0 - galley.size().y) / 2.0), galley, t::ON_COPPER);
}

/// A slim bar with the title that glides in once the large header has scrolled away.
fn stick(app: &App, ui: &mut Ui, rect: Rect, scrolled: f32, source: &Source, page: &Page, out: &mut Actions) {
    let id = Id::unique("stick").with(source);
    let shown = ui.ctx().animate_bool_responsive(id, scrolled > HEADER - 60.0 && !page.tracks.is_empty());
    if shown < 0.01 {
        return;
    }
    let ui = &mut layer(ui, "stick", shown);
    let bar = Rect::from_min_size(rect.min - vec2(0.0, 58.0 * (1.0 - shown)), vec2(rect.width(), 58.0));
    let ground = t::mix(t::PANEL, page_tint(app, ui, page), 0.45);
    ui.painter().rect_filled(bar, CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 }, ground);
    ui.interact(bar, ui.scope_id().with("bar"), Sense::click());
    let rect = Rect::from_center_size(bar.left_center() + vec2(40.0, 0.0), Vec2::splat(36.0));
    let response = press(ui, rect, "play", "Play this page", 11.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    ui.painter().rect_filled(rect.expand(2.0 * lit), 11.0, t::mix(t::COPPER, t::APRICOT, lit));
    t::icon(ui.painter(), Icon::Play, rect.center(), 14.0, t::ON_COPPER);
    if response.clicked() {
        out.push(Action::PlayAll(source.clone()));
    }
    let at = bar.left_center() + vec2(72.0, 0.0);
    line(ui.painter(), at, Align2::LEFT_CENTER, &page.head.title, bold(18.0), t::TEXT, bar.width() - 100.0);
}

fn page_tint(app: &App, ui: &Ui, page: &Page) -> Color32 {
    let url = picture(&page.head.images, 156.0 * ui.ctx().pixels_per_point());
    match url.and_then(|url| app.covers.get(&url)) {
        Some(CoverState::Ready(_, color, _)) => *color,
        _ => t::RUST,
    }
}

fn header(app: &App, ui: &mut Ui, rect: Rect, scrolled: f32, source: &Source, page: &Page, out: &mut Actions) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    anim::shade(ui.painter(), rect, 14.0, t::mix(page_tint(app, ui, page), t::PANEL, 0.25));
    // Stays behind a little and fades while the songs move over it.
    let rect = rect.translate(vec2(0.0, 0.28 * scrolled));
    let ui = &layer(ui, "head", 1.0 - (scrolled - 20.0).max(0.0) / 170.0);
    let art = Rect::from_min_size(rect.min + vec2(28.0, 28.0), Vec2::splat(156.0));
    // Until the page has loaded, it shows what was on the card that led here.
    let departure = flight::departed(ui, source).filter(|_| scrolled < 1.0);
    let images = match &departure {
        Some(departure) if page.head.images.is_empty() => &departure.images,
        _ => &page.head.images,
    };
    let title = match &departure {
        Some(departure) if page.head.title.is_empty() => &departure.name,
        _ => &page.head.title,
    };
    if *source == Source::Liked {
        let beat = if app.reduced { 0.0 } else { (ui.input(|input| input.time) * 2.0).sin() as f32 };
        ui.painter().rect_filled(art, 8.0, t::RUST);
        anim::shine(ui.painter(), art, 8.0, art.right_top(), 170.0, t::APRICOT);
        t::icon(ui.painter(), Icon::Heart, art.center(), 74.0 + 2.5 * beat, t::TEXT);
    } else if matches!(source, Source::Search(_)) {
        ui.painter().rect_filled(art, 8.0, t::mix(t::RUST, t::WINDOW, 0.35));
        t::icon(ui.painter(), Icon::Search, art.center(), 64.0, t::APRICOT);
    } else if departure.as_ref().is_none_or(|departure| !flight::land(app, ui, departure, art)) {
        cover(app, ui, art, images, out);
        if let Source::Item(uri) = source
            && app.playlist(*uri).is_some_and(|playlist| playlist.owned)
        {
            let response = press(ui, art, "picture", "Change the picture", 8.0);
            let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
            ui.painter().rect_filled(art, 8.0, Color32::from_black_alpha(150).gamma_multiply(lit));
            let at = art.center() - vec2(0.0, 6.0 + 6.0 * lit);
            t::icon(ui.painter(), Icon::Picture, at, 34.0, t::TEXT.gamma_multiply(lit));
            let below = art.center() + vec2(0.0, 30.0 - 6.0 * lit);
            let color = t::TEXT.gamma_multiply(lit);
            line(ui.painter(), below, Align2::CENTER_CENTER, "Change picture", bold(13.0), color, 140.0);
            if response.clicked() {
                out.push(Action::Picture(*uri));
            }
        }
    }
    let x = art.right() + 24.0;
    let width = rect.right() - x - 24.0;
    let kind = match source {
        Source::Liked => "Your library",
        Source::Search(_) => "Search results",
        Source::Radio(_) => "Song radio",
        Source::Songs(_) => "All songs",
        Source::Mix(_) => "Made from your library",
        Source::Item(uri) => match uri.kind() {
            rustle_core::Kind::Album => "Album",
            rustle_core::Kind::Artist => "Artist",
            rustle_core::Kind::Playlist => "Playlist",
            _ => "Song",
        },
    };
    let p = ui.painter();
    let reach = page.reach.unwrap_or_default();
    let facts: Vec<String> = [
        reach.monthly.map(|count| format!("{} monthly listeners", grouped(count))),
        reach.followers.map(|count| format!("{} followers", grouped(count))),
        reach.rank.map(|rank| format!("number {} in the world", grouped(rank))),
    ]
    .into_iter()
    .flatten()
    .collect();
    let subtitle = if facts.is_empty() { page.head.subtitle.clone() } else { facts.join("  ·  ") };
    let size = if title.chars().count() > 24 { 28.0 } else { 38.0 };
    // Without a second line the others share its room, instead of leaving a hole.
    let is_short = subtitle.is_empty() && !matches!(source, Source::Search(_));
    let [first, second, last] = if is_short { [20.0, 55.0, 92.0] } else { [12.0, 46.0, 100.0] };
    line(p, pos2(x, art.top() + first), Align2::LEFT_CENTER, kind, bold(13.0), t::SECOND, width);
    line(p, pos2(x, art.top() + second), Align2::LEFT_CENTER, title, bold(size), t::TEXT, width);
    let length: Length = page.tracks.iter().map(|track| track.length).sum();
    let mut about = format!("{}, {}", songs(page.head.total.max(page.tracks.len())), length.rough());
    if page.complete && page.tracks.is_empty() {
        about = "No songs yet".into();
    } else if !page.complete && !page.tracks.is_empty() {
        about.push_str(" so far");
    }
    if matches!(source, Source::Search(_)) {
        artists_found(ui, pos2(x, art.top() + 80.0), width, page, out);
    } else {
        line(p, pos2(x, art.top() + 80.0), Align2::LEFT_CENTER, &subtitle, regular(13.5), t::SECOND, width);
    }
    line(p, pos2(x, art.top() + last), Align2::LEFT_CENTER, &about, regular(13.0), t::MUTED, width);
    let y = art.bottom() - 20.0;
    let mut x = x;
    if !page.tracks.is_empty() {
        let button = Rect::from_min_size(pos2(x, y - 20.0), vec2(108.0, 40.0));
        if text_button(ui, button, "Play all", true, 1.0) {
            out.push(Action::PlayPage(source.clone(), if app.queue.shuffle { None } else { Some(0) }));
        }
        if icon_button(ui, pos2(x + 140.0, y), 18.0, Icon::Shuffle, "Shuffle songs", app.queue.shuffle) {
            out.push(Action::Shuffle);
        }
        x += 180.0;
    } else {
        // The first sign begins exactly below the text.
        x += 7.0;
    }
    let Source::Item(uri) = source else { return };
    if uri.kind() == Kind::Artist && !page.tracks.is_empty() {
        let more = Rect::from_min_size(pos2(x - 10.0, y - 20.0), vec2(108.0, 40.0));
        if text_button(ui, more, "All songs", false, 1.0) {
            out.push(Action::Open(View::Page(Source::Songs(*uri))));
        }
        x += 126.0;
    }
    if page.head.title.is_empty() {
        return;
    }
    if let Some(album) = page.tracks.first().map(|track| &track.album).filter(|album| album.uri == Some(*uri)) {
        let name = format!("album {}", album.name);
        if heart(app, ui, pos2(x + 2.0, y), 19.0, (*uri, &name, app.is_saved(*uri)), true) {
            out.push(Action::Save(album.clone()));
        }
        x += 40.0;
    }
    let mine = app.playlist(*uri);
    if uri.kind() == Kind::Playlist && mine.is_none() {
        if icon_button(ui, pos2(x + 2.0, y), 16.0, Icon::Plus, "Add to your library", false) {
            out.push(Action::Change(Change::Keep { playlist: *uri, keep: true }));
        }
        x += 40.0;
    }
    let menu = |icon: Icon, label: &str, x: f32| {
        let rect = Rect::from_center_size(pos2(x, y), Vec2::splat(36.0));
        let response = press(ui, rect, label, label, 10.0);
        let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
        ui.painter().rect_filled(rect, 10.0, t::HOVER.gamma_multiply(lit));
        t::icon(ui.painter(), icon, rect.center(), 18.0, t::mix(t::SECOND, t::TEXT, lit));
        response
    };
    let shared = menu(Icon::Share, "Share", x + 2.0);
    egui::Popup::menu(&shared).show(|ui| {
        let menu = Menu::begin(ui, 210.0);
        share(&menu, ui, *uri, &page.head.title, out);
    });
    if let Some(playlist) = mine {
        let more = menu(Icon::More, "More for this playlist", x + 42.0);
        egui::Popup::menu(&more).show(|ui| playlist_menu(ui, playlist, out));
    }
}

/// The artists behind the songs that were found, to jump to.
fn artists_found(ui: &Ui, at: Pos2, width: f32, page: &Page, out: &mut Actions) {
    let mut seen = Vec::new();
    let mut x = at.x;
    for artist in page.tracks.iter().filter_map(|track| track.artists.first()) {
        let Some(uri) = artist.uri.filter(|uri| !seen.contains(uri)) else { continue };
        let galley = ui.painter().layout_no_wrap(artist.name.to_string(), regular(12.5), t::TEXT);
        let chip = Rect::from_min_size(pos2(x, at.y - 12.0), vec2(galley.size().x + 22.0, 24.0));
        if chip.right() > at.x + width || seen.len() == 6 {
            break;
        }
        seen.push(uri);
        let response = press(ui, chip, ("artist", uri), &format!("Artist {}", artist.name), 8.0);
        let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
        ui.painter().rect_filled(chip, 8.0, Color32::WHITE.gamma_multiply(0.09 + 0.10 * lit));
        ui.painter().galley(chip.min + vec2(11.0, (24.0 - galley.size().y) / 2.0), galley, t::TEXT);
        if response.clicked() {
            out.push(Action::Open(View::Page(Source::Item(uri))));
        }
        x = chip.right() + 6.0;
    }
}

#[allow(clippy::too_many_arguments)]
fn row(
    app: &App,
    ui: &mut Ui,
    rect: Rect,
    columns: &Columns,
    source: &Source,
    index: usize,
    track: &Track,
    time: f64,
    out: &mut Actions,
) {
    let label = format!("{}, {}", track.name, track.artist_line());
    let response = ui.interact(rect, ui.scope_id().with("row"), Sense::click_and_drag());
    if response.drag_started() {
        response.dnd_set_drag_payload(Dragged { track: track.clone(), from: Some((source.clone(), index)) });
    }
    response.widget_info(|| WidgetInfo::labeled(Role::Button, track.playable, &label));
    let current = app.queue.current().is_some_and(|playing| playing.uri == track.uri);
    // Also while the pointer is on one of the links in the row.
    let over = ui.rect_contains_pointer(rect);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), over);
    let p = ui.painter();
    let ground = if current { 0.05 } else { 0.0 } + 0.045 * lit;
    p.rect_filled(rect.shrink2(vec2(0.0, 1.0)), 10.0, Color32::WHITE.gamma_multiply(ground));
    anim::light(ui, rect.shrink2(vec2(0.0, 1.0)), 10.0, 0.06 * lit);
    if response.has_focus() {
        p.rect_stroke(rect.shrink(1.0), 10.0, Stroke::new(2.0, t::COPPER), StrokeKind::Inside);
    }
    let y = rect.center().y;
    let fade = if track.playable { 1.0 } else { 0.45 };
    let number = pos2(rect.left() + 26.0, y);
    if over && track.playable {
        t::icon(p, Icon::Play, number, 8.0 + 5.0 * lit, t::TEXT);
    } else if current {
        anim::meter(p, number, t::COPPER, time, app.playing && !app.reduced);
    } else {
        line(p, number, Align2::CENTER_CENTER, &(index + 1).to_string(), regular(13.5), t::MUTED, 44.0);
    }
    let art = Rect::from_center_size(pos2(rect.left() + 72.0, y), Vec2::splat(40.0));
    cover(app, ui, art, &track.album.images, out);
    let x = art.right() + 14.0 + 3.0 * lit;
    let width = rect.left() + columns.title - x;
    let title = if current { t::COPPER } else { t::TEXT }.gamma_multiply(fade);
    let name = line(p, pos2(x, y - 10.0), Align2::LEFT_CENTER, &track.name, regular(14.5), title, width - 34.0);
    if track.explicit {
        let mark = Rect::from_center_size(pos2(name.right() + 14.0, y - 9.0), Vec2::splat(14.0));
        p.rect_filled(mark, 3.0, t::ACTIVE);
        line(p, mark.center(), Align2::CENTER_CENTER, "E", bold(9.5), t::SECOND, 14.0);
    }
    names(ui, "artist", pos2(x, y + 10.0), &track.artists, 13.0, t::MUTED, width - 16.0, out);
    if let Some(at) = columns.album {
        let width = columns.released.map_or(rect.width() - 100.0, |end| end - 88.0) - at;
        let at = pos2(rect.left() + at, y);
        link(ui, "album", at, &track.album.name, regular(13.0), t::MUTED, width, track.album.uri, out);
    }
    let released = track.album.released.map(day);
    let plays = app.plays.get(&track.uri).map(|plays| grouped(*plays));
    for (end, text) in [(columns.released, released), (columns.plays, plays)] {
        if let Some(end) = end {
            let at = pos2(rect.left() + end, y);
            line(p, at, Align2::RIGHT_CENTER, text.as_deref().unwrap_or("\u{2013}"), regular(13.0), t::SECOND, 100.0);
        }
    }
    let place = Some((source, index));
    let busy = more(app, ui, pos2(rect.right() - 27.0, y), track, place, over, out);
    if !busy {
        let end = pos2(rect.right() - 16.0, y);
        line(ui.painter(), end, Align2::RIGHT_CENTER, &track.length.to_string(), regular(13.0), t::MUTED, 60.0);
    }
    song_heart(app, ui, pos2(rect.right() - 76.0, y), 15.0, track, over, out);

    let pointer = response.interact_pointer_pos();
    let on_number = pointer.is_none_or(|at| at.x < art.left());
    if track.playable && (response.double_clicked() || response.clicked() && on_number) {
        out.push(Action::PlayPage(source.clone(), Some(index)));
    }
    right_click(ui, &response, rect, |ui| song_menu(app, ui, track, place, out));
}

/// A heart that fills with a small burst when a song is liked. Without a like, it only
/// shows up when it is `wanted`.
pub fn heart(app: &App, ui: &Ui, center: Pos2, size: f32, what: (Uri, &str, bool), wanted: bool) -> bool {
    let (uri, name, liked) = what;
    let label = format!("{} {name}", if liked { "Unlike" } else { "Like" });
    let place = Rect::from_center_size(center, Vec2::splat(size + 14.0));
    let response = press(ui, place, "like", &label, 9.0);
    let time = if app.reduced { 0.0 } else { 0.45 };
    let part = ui.ctx().animate_bool_with_time(response.id.with(uri), liked, time);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    let burst = if liked { (part * std::f32::consts::PI).sin().max(0.0) } else { 0.0 };
    if burst > 0.01 {
        anim::glow(ui.painter(), center, size * 2.4 * part, t::COPPER.gamma_multiply(0.55 * burst));
        for i in 0..6 {
            let angle = i as f32 / 6.0 * std::f32::consts::TAU + 0.3;
            let at = center + vec2(angle.sin(), -angle.cos()) * size * (0.5 + 0.9 * part);
            t::leaf(ui.painter(), at, size * 0.55, angle, [t::COPPER, t::APRICOT], burst);
        }
    }
    let down = if response.is_pointer_button_down_on() { 0.85 } else { 1.0 };
    let size = size * (1.0 + 0.12 * lit + 0.45 * burst) * down;
    if liked {
        t::icon(ui.painter(), Icon::Heart, center, size, t::mix(t::COPPER, t::APRICOT, lit.max(burst)));
    } else if wanted || response.has_focus() || lit > 0.01 {
        t::icon(ui.painter(), Icon::HeartLine, center, size, t::mix(t::SECOND, t::TEXT, lit));
    }
    response.on_hover_text(if liked { "Remove the like" } else { "Like" }).clicked()
}

pub fn song_heart(app: &App, ui: &Ui, center: Pos2, size: f32, track: &Track, wanted: bool, out: &mut Actions) {
    if heart(app, ui, center, size, (track.uri, &track.name, app.is_liked(track.uri)), wanted) {
        out.push(Action::Like(track.clone()));
    }
}

/// Three dots with everything that can be done with a song. Returns whether they are shown.
fn more(
    app: &App,
    ui: &Ui,
    center: Pos2,
    track: &Track,
    place: Option<(&Source, usize)>,
    wanted: bool,
    out: &mut Actions,
) -> bool {
    let rect = Rect::from_center_size(center, Vec2::splat(28.0));
    let response = press(ui, rect, "more", &format!("More for {}", track.name), 9.0);
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    let shown = wanted || open || response.has_focus();
    if shown {
        let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered() || open);
        ui.painter().rect_filled(rect, 9.0, t::HOVER.gamma_multiply(lit));
        t::icon(ui.painter(), Icon::More, center, 17.0, t::mix(t::SECOND, t::TEXT, lit));
    }
    egui::Popup::menu(&response).show(|ui| song_menu(app, ui, track, place, out));
    shown
}

/// `place` is the page that the song is on, and its row there.
fn song_menu(app: &App, ui: &mut Ui, track: &Track, place: Option<(&Source, usize)>, out: &mut Actions) {
    let menu = Menu::begin(ui, 236.0);
    let (_, head) = ui.allocate_space(vec2(236.0, 54.0));
    let art = Rect::from_min_size(head.min + vec2(6.0, 5.0), Vec2::splat(44.0));
    cover(app, ui, art, &track.album.images, out);
    let at = art.right_center() + vec2(12.0, 0.0);
    let width = head.right() - at.x - 8.0;
    line(ui.painter(), at - vec2(0.0, 9.0), Align2::LEFT_CENTER, &track.name, bold(14.0), t::TEXT, width);
    let artists = track.artist_line();
    line(ui.painter(), at + vec2(0.0, 10.0), Align2::LEFT_CENTER, &artists, regular(12.5), t::SECOND, width);
    menu.gap(ui);
    let (icon, label) =
        if app.is_liked(track.uri) { (Icon::Heart, "Remove from liked songs") } else { (Icon::HeartLine, "Like") };
    if menu.item(ui, icon, label) {
        out.push(Action::Like(track.clone()));
    }
    menu.more(ui, Icon::Plus, "Add to playlist", |ui| playlists_menu(app, ui, track, out));
    if menu.item(ui, Icon::Queue, "Add to queue") {
        out.push(Action::Add(track.clone()));
    }
    menu.gap(ui);
    if menu.item(ui, Icon::Radio, "More like this") {
        out.push(Action::Open(View::Page(Source::Radio(track.uri))));
    }
    let artist = track.artists.first().and_then(|artist| artist.uri);
    for (icon, name, uri) in [(Icon::Person, "Go to artist", artist), (Icon::Disc, "Go to album", track.album.uri)] {
        if let Some(uri) = uri
            && menu.item(ui, icon, name)
        {
            out.push(Action::Open(View::Page(Source::Item(uri))));
        }
    }
    menu.gap(ui);
    share(&menu, ui, track.uri, &format!("{} by {artists}", track.name), out);
    if let Some((source @ Source::Item(list), index)) = place
        && app.playlist(*list).is_some_and(|playlist| playlist.editable)
        && let Some(page) = app.pages.get(source)
    {
        menu.gap(ui);
        if menu.danger(ui, Icon::Bin, "Remove from this playlist") {
            let (_, copy) = copy_of(page, index);
            out.push(Action::Change(Change::Remove { playlist: *list, song: track.uri, copy }));
        }
    }
}

/// The playlists a song can be added to.
fn playlists_menu(app: &App, ui: &mut Ui, track: &Track, out: &mut Actions) {
    let menu = Menu::begin(ui, 236.0);
    if menu.item(ui, Icon::Plus, "New playlist ...") {
        out.push(Action::Ask(Dialog::Create { name: String::new(), songs: vec![track.uri] }));
    }
    menu.gap(ui);
    egui::ScrollArea::vertical().max_height(333.0).show(ui, |ui| {
        let menu = Menu::begin(ui, 236.0);
        for playlist in app.playlists.iter().filter(|playlist| playlist.editable) {
            let (art, clicked) = menu.pictured(ui, &playlist.name);
            if ui.is_rect_visible(art) {
                cover(app, ui, art, &playlist.images, out);
            }
            if clicked {
                let (playlist, songs) = (playlist.uri, vec![track.uri]);
                out.push(Action::Change(Change::Add { playlist, songs, twice: false }));
            }
        }
    });
}

fn share(menu: &Menu, ui: &mut Ui, uri: Uri, name: &str, out: &mut Actions) {
    if menu.item(ui, Icon::Link, "Copy link") {
        out.push(Action::Copy(uri.web_url(), "Link copied"));
    }
    if menu.item(ui, Icon::Copy, "Copy name and link") {
        out.push(Action::Copy(format!("{name}\n{}", uri.web_url()), "Name and link copied"));
    }
}

fn playlist_menu(ui: &mut Ui, playlist: &Playlist, out: &mut Actions) {
    let menu = Menu::begin(ui, 216.0);
    let (uri, name) = (playlist.uri, playlist.name.to_string());
    if menu.item(ui, Icon::Play, "Play") {
        out.push(Action::PlayAll(Source::Item(uri)));
    }
    share(&menu, ui, uri, &name, out);
    menu.gap(ui);
    if !playlist.owned {
        if menu.danger(ui, Icon::Bin, "Remove from your library") {
            out.push(Action::Change(Change::Keep { playlist: uri, keep: false }));
        }
        return;
    }
    if menu.item(ui, Icon::Picture, "Change picture ...") {
        out.push(Action::Picture(uri));
    }
    if menu.item(ui, Icon::Pencil, "Rename ...") {
        out.push(Action::Ask(Dialog::Rename { playlist: uri, name: name.clone() }));
    }
    if menu.danger(ui, Icon::Bin, "Delete ...") {
        out.push(Action::Ask(Dialog::Delete { playlist: uri, name }));
    }
}

fn now_playing(app: &App, ui: &mut Ui, rect: Rect, time: f64, out: &mut Actions) {
    let clip = Rect::from_min_max(rect.min, pos2(ui.max_rect().right(), rect.bottom()));
    let mut ui = part(ui, clip, "now playing");
    let ui = &mut ui;
    ui.painter().rect_filled(rect, 14.0, GLASS);
    let x = rect.left() + 16.0;
    let width = rect.width() - 32.0;
    let Some(track) = app.queue.current() else { return idle(app, ui, rect, time, out) };
    let side = width.min(rect.height() * 0.42);
    let art = Rect::from_min_size(pos2(x + (width - side) / 2.0, rect.top() + 16.0), Vec2::splat(side));
    anim::glow(ui.painter(), art.center() + vec2(0.0, 20.0), side * 0.95, tint(app, ui).gamma_multiply(0.45));
    let (come, before) = turn(app, ui, "now", track);
    match before {
        Some(before) => {
            // The old cover makes room for the new one, like records in a box.
            let far = (width + 40.0) * app.song_from;
            let old = art.translate(vec2(-far * come, 0.0)).shrink(0.12 * side * come);
            cover(app, &layer(ui, "old cover", 1.0 - come), old, &before, out);
            cover(app, ui, art.translate(vec2(far * (1.0 - come), 0.0)), &track.album.images, out);
        }
        None => cover(app, ui, art.shrink(10.0 * (1.0 - come)), &track.album.images, out),
    }
    let ui = &mut layer(ui, "song", 0.25 + 0.75 * come);
    let whole = Rect::from_min_max(art.left_top(), pos2(art.right(), art.bottom() + 34.0));
    let song = ui.interact(whole, ui.scope_id().with("now"), Sense::click_and_drag());
    if song.drag_started() {
        song.dnd_set_drag_payload(Dragged { track: track.clone(), from: None });
    }
    let x = x + 22.0 * app.song_from * (1.0 - come);
    let mut y = art.bottom() + 22.0;
    line(ui.painter(), pos2(x, y), Align2::LEFT_CENTER, &track.name, bold(19.0), t::TEXT, width - 70.0);
    song_heart(app, ui, pos2(x + width - 44.0, y), 17.0, track, true, out);
    more(app, ui, pos2(x + width - 12.0, y), track, None, true, out);
    names(ui, "artist", pos2(x, y + 24.0), &track.artists, 14.0, t::SECOND, width, out);
    // The heart and the lines below the name belong to the song too.
    let all = Rect::from_min_max(art.left_top(), pos2(x + width, y + 76.0));
    right_click(ui, &song, all, |ui| song_menu(app, ui, track, None, out));
    let mut about = track.album.name.to_string();
    if !app.quality.is_empty() {
        about = format!("{about}  ·  {} quality", app.quality);
    }
    let place = pos2(x, y + 45.0);
    link(ui, "album", place, &about, regular(12.5), t::MUTED, width, track.album.uri, out);
    let released = track.album.released.map(|date| format!("Released {}", day(date)));
    let plays = app.plays.get(&track.uri).map(|plays| format!("{} plays", grouped(*plays)));
    let facts: Vec<String> = released.into_iter().chain(plays).collect();
    line(ui.painter(), pos2(x, y + 64.0), Align2::LEFT_CENTER, &facts.join("  ·  "), regular(12.5), t::MUTED, width);
    if app.times > 0 {
        let times = if app.times == 1 { "once".to_owned() } else { format!("{} times", app.times) };
        let text = format!("You heard it {times} in Rustle before");
        line(ui.painter(), pos2(x, y + 83.0), Align2::LEFT_CENTER, &text, regular(12.5), t::MUTED, width);
        y += 19.0;
    }
    y += 94.0;
    let title = if app.is_shared() { "Next for everybody" } else { "Next up" };
    line(ui.painter(), pos2(x, y), Align2::LEFT_CENTER, title, bold(14.5), t::TEXT, width);
    y += 14.0 + 30.0 * (1.0 - come);
    let place = Rect::from_min_max(pos2(rect.left() + 8.0, y), pos2(rect.right() - 8.0, rect.bottom() - 6.0));
    if place.height() > NEXT {
        next_up(app, ui, place, out);
    }
}

/// Before the first song. Songs may wait in the queue already.
fn idle(app: &App, ui: &mut Ui, rect: Rect, time: f64, out: &mut Actions) {
    let is_ready = app.queue.added().len() > 0;
    let y = if is_ready { rect.top() + 172.0 } else { rect.center().y - 20.0 };
    let at = pos2(rect.center().x, anim::glide(ui, Id::unique("idle"), y, app.reduced));
    let sway = if app.reduced { 0.0 } else { (time * 0.9).sin() as f32 * 5.0 };
    let (p, width) = (ui.painter(), rect.width() - 32.0);
    anim::glow(p, at - vec2(0.0, 80.0), 120.0, t::COPPER.gamma_multiply(0.30));
    t::mark(p, at - vec2(0.0, 80.0 + sway), 64.0, None);
    line(p, at, Align2::CENTER_CENTER, "Nothing is playing", bold(15.0), t::TEXT, width);
    let hint = if is_ready { "Press play to start your queue" } else { "Pick a song, or press DJ" };
    line(p, at + vec2(0.0, 24.0), Align2::CENTER_CENTER, hint, regular(13.0), t::MUTED, width);
    if is_ready {
        let y = at.y + 70.0;
        line(p, pos2(rect.left() + 16.0, y), Align2::LEFT_CENTER, "Next up", bold(14.5), t::TEXT, width);
        let place = Rect::from_min_max(pos2(rect.left() + 8.0, y + 14.0), rect.max - vec2(8.0, 6.0));
        next_up(app, ui, place, out);
    }
}

const NEXT: f32 = 50.0;

/// How far a new song has come into a place on screen, and the cover that was there before
/// if it is another one.
fn turn(app: &App, ui: &Ui, place: &str, track: &Track) -> (f32, Option<Arc<[Image]>>) {
    type Shown = (Uri, Arc<[Image]>, Option<Arc<[Image]>>, f64);
    let (id, time) = (Id::unique(("turn", place)), ui.input(|input| input.time));
    // A song that ended while this place was hidden does not matter any more.
    let is_back = anim::appeared(ui, id.with("place")) <= 0.0;
    let shown = ui.data(|data| data.get_temp::<Shown>(id)).filter(|_| !is_back);
    let new = || {
        // The first song of all comes in as well, but not one that was playing all along.
        let at = if app.loading == Some(track.uri) { time } else { -9.0 };
        (track.uri, track.album.images.clone(), None, at)
    };
    let mut shown = shown.unwrap_or_else(new);
    if shown.0 != track.uri {
        let before = Some(shown.1).filter(|images| *images != track.album.images);
        shown = (track.uri, track.album.images.clone(), before, time);
    }
    let part = if app.reduced { 1.0 } else { ((time - shown.3) / 0.5) as f32 };
    if part < 1.0 {
        ui.ctx().request_repaint();
    }
    let before = shown.2.clone().filter(|_| part < 1.0);
    ui.data_mut(|data| data.insert_temp(id, shown));
    (anim::ease_out(part), before)
}

/// Opens a menu at the pointer after a right click anywhere in `rect`, also on the links
/// and buttons in it, which would keep the click for themselves.
fn right_click(ui: &Ui, response: &Response, rect: Rect, content: impl FnOnce(&mut Ui)) {
    let clicked = ui.rect_contains_pointer(rect) && ui.input(|input| input.pointer.secondary_clicked());
    let open = clicked.then_some(egui::SetOpenCommand::Bool(true));
    egui::Popup::context_menu(response).open_memory(open).show(content);
}

/// The songs that come next. Every one of them can be used like in a list.
fn next_up(app: &App, ui: &mut Ui, place: Rect, out: &mut Actions) {
    let mut inner = ui.new_child(UiBuilder::new().max_rect(place).id_salt("next up"));
    inner.set_clip_rect(place.intersect(ui.clip_rect()));
    inner.spacing_mut().item_spacing.y = 0.0;
    let shared = app.party.waiting.iter().enumerate();
    let shared = shared.map(|(i, song)| (Place::Shared(i), song.uri, song.track.as_ref()));
    let own = app.queue.added().chain(app.queue.upcoming()).enumerate();
    let own = own.map(|(i, track)| (Place::Own(i), track.uri, Some(track)));
    // A guest's own songs go on after the group. One of the host's may wait for all already.
    let hidden = if app.is_guest() { usize::MAX } else { usize::from(app.is_first_shared()) };
    let by_hand = app.queue.added().len();
    let total = app.party.waiting.len() + (by_hand + app.queue.upcoming().len()).saturating_sub(hidden);
    let mine = app.queue.added().chain(app.queue.upcoming()).nth(hidden).map(|track| track.uri);
    let first = app.party.waiting.first().map(|song| song.uri).or(mine);
    let state = Id::unique((total, by_hand, app.queue.shuffle, first)).value() as u32;
    let is_changing = anim::reaction(ui, Id::unique("queue"), false, state) < 1.0;
    let mut seen: HashMap<Uri, usize> = HashMap::new();
    let area = egui::ScrollArea::vertical().id_salt("next up").auto_shrink(false).scroll_source(scrolling(app));
    area.show_rows(&mut inner, NEXT, total, |ui, visible| {
        let songs = shared.chain(own.skip(hidden)).enumerate().skip(visible.start).take(visible.len());
        for (index, (place, uri, track)) in songs {
            let (_, row) = ui.allocate_space(vec2(ui.available_width(), NEXT));
            // Songs glide to their new places, so each one is known by what it is.
            let copy = seen.entry(uri).or_default();
            let id = Id::unique(("next", uri, *copy));
            *copy += 1;
            let (shift, shown) = moved(ui, id, index, NEXT, is_changing, app.reduced);
            let row = row.translate(vec2(0.0, shift));
            let mut ui = part(ui, row, &format!("next {index}"));
            ui.multiply_opacity(shown);
            let Some(track) = track else {
                nameless(&ui, row);
                continue;
            };
            let added = match place {
                Place::Own(i) if i < by_hand => Some(i),
                _ => None,
            };
            let line = SongLine { label: "Next", play: Action::Jump(place), added, from: None, note: None };
            song_line(app, &ui, row, track, line, out);
        }
    });
}

/// A song whose name is still on the way.
fn nameless(ui: &Ui, row: Rect) {
    let time = ui.input(|input| input.time);
    ui.ctx().request_repaint_after(Duration::from_millis(33));
    let art = Rect::from_center_size(pos2(row.left() + 26.0, row.center().y), Vec2::splat(36.0));
    anim::waiting(ui.painter(), art, 4.0, time);
    for (y, wide) in [(-8.0, 130.0), (9.0, 84.0)] {
        let at = pos2(art.right() + 12.0, row.center().y + y - 5.0);
        anim::waiting(ui.painter(), Rect::from_min_size(at, vec2(wide, 10.0)), 3.0, time);
    }
}

/// What is special about a song in a short list.
pub struct SongLine<'a> {
    /// What this list is, for screen readers.
    pub label: &'a str,
    pub play: Action,
    /// Its place among the songs that were put into the queue by hand.
    pub added: Option<usize>,
    pub from: Option<(Source, usize)>,
    /// A few words at the end of the row.
    pub note: Option<String>,
}

/// A song in little room, that can do everything a song in a page can.
pub fn song_line(app: &App, ui: &Ui, row: Rect, track: &Track, song: SongLine<'_>, out: &mut Actions) {
    let response = ui.interact(row, ui.scope_id().with("next"), Sense::click_and_drag());
    if response.drag_started() {
        response.dnd_set_drag_payload(Dragged { track: track.clone(), from: song.from.clone() });
    }
    let label = format!("{}: {}, {}", song.label, track.name, track.artist_line());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    let over = ui.rect_contains_pointer(row);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), over);
    ui.painter().rect_filled(row.shrink2(vec2(0.0, 1.0)), 9.0, Color32::WHITE.gamma_multiply(0.05 * lit));
    anim::light(ui, row.shrink2(vec2(0.0, 1.0)), 9.0, 0.07 * lit);
    if response.has_focus() {
        ui.painter().rect_stroke(row.shrink(1.0), 9.0, Stroke::new(2.0, t::COPPER), StrokeKind::Inside);
    }
    let art = Rect::from_center_size(pos2(row.left() + 26.0, row.center().y), Vec2::splat(36.0));
    cover(app, ui, art, &track.album.images, out);
    if lit > 0.01 {
        ui.painter().rect_filled(art, 6.0, Color32::from_black_alpha(140).gamma_multiply(lit));
        t::icon(ui.painter(), Icon::Play, art.center(), 9.0 + 4.0 * lit, t::TEXT.gamma_multiply(lit));
    }
    let y = row.center().y;
    let busy = more(app, ui, pos2(row.right() - 18.0, y), track, None, over, out);
    let mut end = row.right() - if busy { 36.0 } else { 8.0 };
    if let Some(index) = song.added.filter(|_| over) {
        if icon_button(ui, pos2(end - 10.0, y), 10.0, Icon::Close, "Remove from queue", false) {
            out.push(Action::RemoveAdded(index));
        }
        end -= 24.0;
    } else if song.added.is_some() {
        // Shows that the listener put it here.
        ui.painter().circle_filled(pos2(end - 6.0, y), 3.0, t::COPPER);
        end -= 16.0;
    }
    if let Some(note) = &song.note {
        let at = pos2(end - 4.0, y);
        end = line(ui.painter(), at, Align2::RIGHT_CENTER, note, regular(12.5), t::SECOND, row.width() * 0.42).left();
    }
    let at = pos2(art.right() + 12.0 + 2.0 * lit, y);
    let width = end - at.x - 4.0;
    line(ui.painter(), at - vec2(0.0, 8.0), Align2::LEFT_CENTER, &track.name, regular(13.5), t::TEXT, width);
    let artists = track.artist_line();
    line(ui.painter(), at + vec2(0.0, 9.0), Align2::LEFT_CENTER, &artists, regular(12.0), t::MUTED, width);
    let on_cover = response.interact_pointer_pos().is_none_or(|at| at.x < art.right());
    let play = response.double_clicked() || response.clicked() && on_cover;
    let place = song.from.as_ref().map(|(source, index)| (source, *index));
    right_click(ui, &response, row, |ui| song_menu(app, ui, track, place, out));
    if play {
        out.push(song.play);
    }
}

/// Text that leads to a page, underlined under the pointer.
#[allow(clippy::too_many_arguments)]
fn link(
    ui: &Ui,
    id: impl egui::AsIdSalt,
    at: Pos2,
    text: &str,
    font: egui::FontId,
    color: Color32,
    width: f32,
    to: Option<Uri>,
    out: &mut Actions,
) -> Rect {
    let place = line(ui.painter(), at, Align2::LEFT_CENTER, text, font.clone(), color, width);
    let Some(uri) = to else { return place };
    let response = ui.interact(place.expand2(vec2(0.0, 2.0)), ui.scope_id().with(id), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, text));
    if response.hovered() || response.has_focus() {
        let bright = t::mix(color, t::TEXT, 0.8);
        line(ui.painter(), at, Align2::LEFT_CENTER, text, font, bright, width);
        ui.painter().hline(place.x_range(), place.bottom() - 1.0, Stroke::new(1.0, bright));
    }
    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        out.push(Action::Open(View::Page(Source::Item(uri))));
    }
    place
}

/// The artists of a song, each one a link of its own.
#[allow(clippy::too_many_arguments)]
pub fn names(
    ui: &Ui,
    id: &str,
    at: Pos2,
    artists: &[ArtistRef],
    size: f32,
    color: Color32,
    width: f32,
    out: &mut Actions,
) {
    let mut x = at.x;
    for (i, artist) in artists.iter().enumerate() {
        let left = at.x + width - x;
        if left < 24.0 {
            break;
        }
        if i > 0 {
            x = line(ui.painter(), pos2(x, at.y), Align2::LEFT_CENTER, ", ", regular(size), color, left).right();
        }
        let place = pos2(x, at.y);
        x = link(ui, (id, i), place, &artist.name, regular(size), color, at.x + width - x, artist.uri, out).right();
    }
}

fn songs(count: usize) -> String {
    format!("{count} song{}", if count == 1 { "" } else { "s" })
}

/// 1234567 becomes 1,234,567.
pub fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// As exact as it is known: `1999`, `Apr 1999` or `21 Apr 1999`.
fn day(date: ReleaseDate) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    match (date.day, usize::from(date.month).checked_sub(1).and_then(|month| MONTHS.get(month))) {
        (0, Some(month)) => format!("{month} {}", date.year),
        (day, Some(month)) => format!("{day} {month} {}", date.year),
        (_, None) => date.year.to_string(),
    }
}

/// Where the columns of a list of songs are, from the left edge of a row.
struct Columns {
    /// End of the title and the artists.
    title: f32,
    album: Option<f32>,
    /// Right ends.
    released: Option<f32>,
    plays: Option<f32>,
}

impl Columns {
    fn new(source: &Source, width: f32) -> Self {
        let counted = match source {
            Source::Songs(_) => true,
            Source::Item(uri) => matches!(uri.kind(), Kind::Album | Kind::Artist),
            _ => false,
        };
        if counted {
            let released = (width > 460.0).then_some(width - 210.0);
            return Self { title: width - 310.0, album: None, released, plays: Some(width - 104.0) };
        }
        if width <= 620.0 {
            return Self { title: width - 90.0, album: None, released: None, plays: None };
        }
        Self { title: width * 0.47, album: Some(width * 0.47), released: Some(width - 104.0), plays: None }
    }
}

/// The names of the columns. For all songs of an artist they also sort.
fn titles(ui: &Ui, row: Rect, columns: &Columns, source: &Source, page: &Page, out: &mut Actions) {
    let p = ui.painter();
    let left = |x: f32| pos2(row.left() + x, row.center().y);
    line(p, left(26.0), Align2::CENTER_CENTER, "#", regular(12.0), t::MUTED, 30.0);
    line(p, left(106.0), Align2::LEFT_CENTER, "Title", regular(12.0), t::MUTED, 100.0);
    if let Some(x) = columns.album {
        line(p, left(x), Align2::LEFT_CENTER, "Album", regular(12.0), t::MUTED, 100.0);
    }
    for (x, name, order) in [(columns.released, "Released", Order::Newest), (columns.plays, "Plays", Order::Plays)] {
        let Some(x) = x else { continue };
        let sortable = matches!(source, Source::Songs(_));
        let place = Rect::from_min_max(left(x - 74.0) - vec2(0.0, 11.0), left(x + 8.0) + vec2(0.0, 11.0));
        let chosen = page.order == Some(order);
        let mut color = if chosen { t::COPPER } else { t::MUTED };
        if sortable {
            let response = press(ui, place, name, &format!("Sort by {}", name.to_lowercase()), 6.0);
            let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
            p.rect_filled(place, 6.0, Color32::WHITE.gamma_multiply(0.05 + 0.07 * lit));
            color = t::mix(color, t::TEXT, 0.6 * lit);
            if response.clicked() {
                out.push(Action::Sort(source.clone(), order));
            }
        }
        let name = if chosen { format!("{name} \u{2193}") } else { name.to_owned() };
        line(p, left(x), Align2::RIGHT_CENTER, &name, regular(12.0), color, 80.0);
    }
}

/// A bar to drag. Returns the chosen part while dragging, and whether it was let go.
pub fn slider(ui: &Ui, rect: Rect, label: &str, value: f32) -> Option<(f32, bool)> {
    wavy_slider(ui, rect, label, value, 0.0)
}

/// The same with a line that waves up to the knob, `high` pixels to each side.
fn wavy_slider(ui: &Ui, rect: Rect, label: &str, value: f32, high: f32) -> Option<(f32, bool)> {
    let response = ui.interact(rect.expand2(vec2(0.0, 9.0)), ui.scope_id().with(label), Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::slider(true, value.into(), label));
    let at = response.interact_pointer_pos().map(|at| ((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0));
    // Stays under the pointer, but runs to a value that something else has changed.
    let is_held = at.is_some() || anim::is_still(ui);
    let to = at.unwrap_or(value).clamp(0.0, 1.0) * rect.width();
    let shown = anim::glide(ui, response.id.with("knob"), to, is_held) / rect.width();
    let lit = ui.ctx().animate_bool_with_time(response.id.with("lit"), response.hovered() || response.dragged(), 0.10);
    let p = ui.painter();
    let done = Rect::from_min_size(rect.min, vec2(rect.width() * shown, rect.height()));
    let color = t::mix(t::TEXT, t::COPPER, lit);
    if high < 0.05 {
        p.rect_filled(rect, 3.0, t::ACTIVE);
        p.rect_filled(done, 3.0, color);
    } else {
        p.rect_filled(rect.with_min_x(done.right()), 3.0, t::ACTIVE);
        let phase = (ui.input(|input| input.time) * 3.4 % std::f64::consts::TAU) as f32;
        let point = |i: usize| {
            let x = (done.left() + 2.0 + 2.5 * i as f32).min(done.right());
            // Calm at both ends.
            let ends = ((x - done.left()).min(done.right() - x) / 18.0).clamp(0.0, 1.0);
            pos2(x, done.center().y + high * ends * (x * 0.19 - phase).sin())
        };
        let points: Vec<Pos2> = (0..=(done.width() / 2.5) as usize).map(point).collect();
        for end in points.first().into_iter().chain(points.last()) {
            p.circle_filled(*end, 2.0, color);
        }
        p.add(Shape::line(points, Stroke::new(4.0, color)));
    }
    if lit > 0.0 {
        p.rect_filled(Rect::from_center_size(done.right_center(), Vec2::splat(13.0 * lit)), 4.0, t::TEXT);
    }
    if response.has_focus() {
        p.rect_stroke(rect.expand(5.0), 6.0, Stroke::new(2.0, t::COPPER), StrokeKind::Inside);
    }
    Some((at?, response.drag_stopped() || response.clicked()))
}

fn clock(time: Duration) -> String {
    Length(time.as_millis().min(u32::MAX.into()) as u32).to_string()
}

fn player_bar(app: &App, ui: &mut Ui, rect: Rect, dj: Pos2, frame: &SwooshFrame, out: &mut Actions) {
    let ui = &mut part(ui, rect, "player");
    ui.painter().rect_filled(rect, 0.0, Color32::from_rgba_premultiplied(11, 9, 9, 190));
    let y = rect.center().y;
    let side = ((rect.width() - 420.0) / 2.0).clamp(150.0, 330.0);
    if let Some(track) = app.queue.current() {
        let (come, before) = turn(app, ui, "bar", track);
        let art = Rect::from_min_size(pos2(rect.left() + 16.0, y - 28.0), Vec2::splat(56.0));
        if let Some(before) = &before {
            let old = art.translate(vec2(0.0, -74.0 * app.song_from * come));
            cover(app, &layer(ui, "old cover", 1.0 - come), old, before, out);
        }
        let ui = &mut layer(ui, "song", 0.2 + 0.8 * come);
        let below = if before.is_some() { 74.0 * app.song_from * (1.0 - come) } else { 0.0 };
        cover(app, ui, art.translate(vec2(0.0, below)), &track.album.images, out);
        let at = art.right_center() + vec2(14.0 + 12.0 * app.song_from * (1.0 - come), 0.0);
        let width = side - 128.0;
        song_heart(app, ui, at + vec2(width + 20.0, 0.0), 17.0, track, true, out);
        let whole = Rect::from_min_max(art.left_top(), pos2(at.x + width + 36.0, art.bottom()));
        let song = ui.interact(art, ui.scope_id().with("now"), Sense::click_and_drag());
        if song.drag_started() {
            song.dnd_set_drag_payload(Dragged { track: track.clone(), from: None });
        }
        right_click(ui, &song, whole, |ui| song_menu(app, ui, track, None, out));
        let (above, below) = (at - vec2(0.0, 10.0), at + vec2(0.0, 11.0));
        link(ui, "title", above, &track.name, bold(14.5), t::TEXT, width, track.album.uri, out);
        names(ui, "artist", below, &track.artists, 13.0, t::MUTED, width, out);
    }

    let half = (rect.width() * 0.22 - 80.0).clamp(110.0, 260.0);
    // In a narrow window, the end of the bar and its time stay clear of the DJ's button.
    let x = (rect.center().x - 20.0).min(dj.x - 69.0 - half);
    let controls = y - 13.0;
    let repeat = if app.queue.repeat == Repeat::One { Icon::RepeatOne } else { Icon::Repeat };
    for (dx, icon, label, on, action) in [
        (-104.0, Icon::Shuffle, "Shuffle (Ctrl+S)", app.queue.shuffle, Action::Shuffle),
        (-56.0, Icon::Previous, "Previous (Ctrl+Left)", false, Action::Previous),
        (56.0, Icon::Next, "Next (Ctrl+Right)", false, Action::Next),
        (104.0, repeat, "Repeat (Ctrl+R)", app.queue.repeat != Repeat::Off, Action::Repeat),
    ] {
        if icon_button(ui, pos2(x + dx, controls), 16.0, icon, label, on) {
            out.push(action);
        }
    }
    let busy = app.playing || app.dj.speaking.is_some();
    let play = Rect::from_center_size(pos2(x, controls), Vec2::splat(42.0));
    let response = press(ui, play, "play", if busy { "Pause" } else { "Play" }, 12.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    let play = play.expand(lit * 1.5 - if response.is_pointer_button_down_on() { 3.0 } else { 0.0 });
    let part = anim::reaction(ui, response.id, response.clicked(), u32::from(busy));
    anim::ripple(ui, play, 12.0, 8.0, t::COPPER, part);
    ui.painter().rect_filled(play, 12.0, t::TEXT);
    // Play turns into pause: one shrinks away while the other grows.
    let turn = ui.ctx().animate_bool_responsive(response.id.with("busy"), busy);
    for (icon, part) in [(Icon::Play, 1.0 - 2.0 * turn), (Icon::Pause, 2.0 * turn - 1.0)] {
        if part > 0.0 {
            t::icon(ui.painter(), icon, play.center(), 7.0 + 10.0 * part, t::ON_COPPER);
        }
    }
    if response.clicked() {
        out.push(Action::PlayPause);
    }

    let length = app.length();
    let bar = Rect::from_center_size(pos2(x, y + 27.0), vec2(half * 2.0, 5.0));
    let part = if length.is_zero() { 0.0 } else { app.position().as_secs_f32() / length.as_secs_f32() };
    let mut shown = app.position();
    // Calm in a pause, and while another program is in front: then there are few pictures per
    // second, and the waves would jump.
    let is_waving = app.playing && !app.reduced && ui.input(|input| input.focused);
    let waves = ui.ctx().animate_bool_with_time(Id::unique("waves"), is_waving, 0.6);
    if let Some((to, done)) = wavy_slider(ui, bar, "Position", part, 3.2 * waves * waves * (3.0 - 2.0 * waves)) {
        shown = length.mul_f32(to);
        if done && !length.is_zero() {
            out.push(Action::Seek(to));
        }
    }
    line(
        ui.painter(),
        bar.left_center() - vec2(10.0, 0.0),
        Align2::RIGHT_CENTER,
        &clock(shown),
        regular(12.0),
        t::MUTED,
        60.0,
    );
    line(
        ui.painter(),
        bar.right_center() + vec2(10.0, 0.0),
        Align2::LEFT_CENTER,
        &clock(length),
        regular(12.0),
        t::MUTED,
        60.0,
    );

    dj_button(app, ui, dj, frame, out);
    let here = *app.view() == View::Lyrics;
    let label = if here { "Close lyrics" } else { "Lyrics" };
    if icon_button(ui, pos2(rect.right() - 236.0, y), 17.0, Icon::Microphone, label, here) {
        out.push(Action::Toggle(View::Lyrics));
    }
    if icon_button(ui, queue_place(rect), 17.0, Icon::Queue, "Now playing and queue", app.panel && !here) {
        out.push(Action::TogglePanel);
    }
    let mute = Rect::from_center_size(pos2(rect.right() - 154.0, y), Vec2::splat(35.0));
    let response = press(ui, mute, "mute", "Mute (M)", 10.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    ui.painter().rect_filled(mute, 10.0, t::HOVER.gamma_multiply(lit));
    let muted = ui.ctx().animate_bool_responsive(response.id.with("muted"), app.volume <= 0.0);
    let size = if response.is_pointer_button_down_on() { 15.0 } else { 17.0 };
    t::speaker(ui.painter(), mute.center(), size, t::mix(t::SECOND, t::TEXT, lit), app.volume, muted);
    if response.on_hover_text("Mute (M)").clicked() {
        out.push(Action::Mute);
    }
    let bar = Rect::from_min_size(pos2(rect.right() - 128.0, y - 2.5), vec2(104.0, 5.0));
    if let Some((volume, _)) = slider(ui, bar, "Volume", app.volume)
        && (volume - app.volume).abs() > 0.004
    {
        out.push(Action::Volume(volume));
    }
}

/// The button that shows the songs that come next, on the bar at the bottom.
fn queue_place(player: Rect) -> Pos2 {
    pos2(player.right() - 196.0, player.center().y)
}

fn dj_button(app: &App, ui: &Ui, center: Pos2, frame: &SwooshFrame, out: &mut Actions) {
    let rect = Rect::from_center_size(center, Vec2::splat(46.0));
    let response = press(ui, rect, "dj", if app.dj.swoosh.is_open() { "Close the DJ" } else { "DJ" }, 14.0);
    let lit = ui.ctx().animate_bool_with_time(response.id.with("lit"), response.hovered(), 0.12);
    let down = ui.ctx().animate_bool_with_time(response.id.with("down"), response.is_pointer_button_down_on(), 0.07);
    let glow = (frame.glow() + 0.25 * lit).min(1.0);
    for ring in 1..=8 {
        let color = t::COPPER.gamma_multiply(0.09 * glow);
        ui.painter().rect_filled(rect.expand(ring as f32 * 2.6), 14.0 + ring as f32 * 2.6, color);
    }
    let rect = rect.shrink(3.0 * down);
    ui.painter().rect_filled(rect, 14.0, t::mix(t::COPPER, t::APRICOT, lit * 0.6));
    t::mark(ui.painter(), rect.center() - vec2(1.0, 0.0), 24.0 - 3.0 * down, Some(t::ON_COPPER));
    if response.on_hover_text("DJ (Ctrl+D)").clicked() {
        out.push(Action::Dj);
    }
}

/// A shape as wide as the stage, up to a curve. `rows` colors it from bottom to top.
fn wave(ui: &Ui, stage: Rect, edge: impl Fn(f32) -> f32, rows: usize, color: impl Fn(f32, f32) -> Color32) {
    const COLUMNS: usize = 72;
    let mut mesh = egui::Mesh::default();
    for i in 0..=COLUMNS {
        let x = i as f32 / COLUMNS as f32;
        let height = edge(x).max(0.0);
        for k in 0..=rows {
            let up = height * k as f32 / rows as f32;
            let at = pos2(stage.left() + x * stage.width(), stage.bottom() - up * stage.height());
            mesh.colored_vertex(at, color(x, up));
        }
        // One more, see-through and just above, keeps the edge smooth.
        let top = pos2(stage.left() + x * stage.width(), stage.bottom() - height * stage.height() - 1.5);
        mesh.colored_vertex(top, Color32::TRANSPARENT);
        if i > 0 {
            let tall = rows as u32 + 2;
            let start = i as u32 * tall;
            for k in start..start + tall - 1 {
                mesh.add_triangle(k, k + 1, k - tall);
                mesh.add_triangle(k + 1, k - tall, k - tall + 1);
            }
        }
    }
    ui.painter().add(Shape::mesh(mesh));
}

fn dj_stage(app: &App, ui: &mut Ui, stage: Rect, frame: &SwooshFrame, time: f64, out: &mut Actions) {
    let ui = &mut part(ui, stage, "dj");
    let fade = frame.opacity();
    ui.painter().rect_filled(stage, 0.0, Color32::BLACK.gamma_multiply(frame.backdrop().dim));
    for i in (0..RIBBONS).rev() {
        let color = RIBBON[i].gamma_multiply(fade);
        wave(ui, stage, |x| frame.ribbon(i, x), 1, |_, _| color);
    }
    let ground = |x: f32, up: f32| {
        let glow = (1.0 - ((x - 0.5) * 1.5).hypot((up - 0.60) * 1.3)).max(0.0);
        let base = t::mix(Color32::from_rgb(24, 17, 15), Color32::from_rgb(44, 28, 22), up);
        t::mix(base, Color32::from_rgb(138, 66, 38), glow * glow * 0.55).gamma_multiply(fade)
    };
    wave(ui, stage, |x| frame.edge(x), 14, ground);
    for i in 0..GUST_LEAVES {
        let pose = frame.gust_leaf(i);
        let at = pos2(stage.left() + pose.x * stage.width(), stage.bottom() - pose.y * stage.height());
        let color = RIBBON[i % RIBBONS];
        t::leaf(ui.painter(), at, 40.0 * pose.size, pose.angle, [color, t::mix(color, t::TEXT, 0.35)], pose.opacity);
    }
    if app.dj.swoosh.is_open() {
        // Swallows clicks that would otherwise reach the page behind.
        ui.interact(stage, ui.scope_id().with("floor"), Sense::click_and_drag());
    }

    let center = pos2(stage.center().x, stage.top() + stage.height() * 0.25);
    let scale = (stage.height() / 640.0).clamp(0.6, 1.15);
    for (i, (dx, dy, angle, length, colors)) in t::MARK.into_iter().enumerate() {
        let pose = frame.mark_leaf(i);
        // The leaves become the voice meter while the DJ is talking.
        let voice = if app.dj.speaking.is_some() {
            let wobble = (time * (9.0 + 2.3 * i as f64)).sin() * (time * 4.1 + i as f64).sin();
            1.0 + 0.16 * wobble as f32
        } else {
            1.0
        };
        let at = pos2(center.x + dx * scale + pose.x * stage.width(), center.y + dy * scale - pose.y * stage.height());
        t::leaf(ui.painter(), at, length * scale * pose.size * voice, pose.angle + angle, colors, pose.opacity * fade);
    }

    let item = |index: usize| {
        let item = frame.item(index);
        (item.opacity * fade, item.offset * 34.0)
    };
    let (shown, down) = item(0);
    let y = center.y + 92.0 * scale + down;
    let words = app.dj.line.clone();
    let font = bold(if stage.width() > 900.0 { 24.0 } else { 19.0 });
    let mut job =
        egui::text::LayoutJob::simple(words, font, t::TEXT.gamma_multiply(shown), (stage.width() - 80.0).min(760.0));
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    let mut y = y + galley.size().y;
    ui.painter().galley(pos2(stage.center().x, y - galley.size().y), galley, t::TEXT);
    y += 26.0;

    let current = app.queue.current().filter(|_| app.dj.speaking.is_none()).map(|track| track.uri);
    let width = (stage.width() - 60.0).min(620.0);
    for (i, (slot, track)) in app.dj.set.iter().enumerate() {
        let (shown, down) = item(i + 1);
        let row = Rect::from_min_size(pos2(stage.center().x - width / 2.0, y + down), vec2(width, 46.0));
        if row.bottom() > stage.bottom() - 76.0 {
            break;
        }
        let playing = current == Some(track.uri);
        if playing {
            ui.painter().rect_filled(row, 10.0, Color32::WHITE.gamma_multiply(0.08 * shown));
        }
        if shown > 0.5 {
            let art = Rect::from_min_size(row.min + vec2(6.0, 5.0), Vec2::splat(36.0));
            cover(app, ui, art, &track.album.images, out);
        }
        let at = row.left_center() + vec2(56.0, 0.0);
        let color = if playing { t::APRICOT } else { t::TEXT }.gamma_multiply(shown);
        let quiet = t::SECOND.gamma_multiply(shown);
        line(ui.painter(), at - vec2(0.0, 9.0), Align2::LEFT_CENTER, &track.name, bold(14.0), color, width * 0.5);
        line(
            ui.painter(),
            at + vec2(0.0, 9.0),
            Align2::LEFT_CENTER,
            &track.artist_line(),
            regular(12.5),
            quiet,
            width * 0.5,
        );
        let end = row.right_center() - vec2(12.0, 0.0);
        line(ui.painter(), end, Align2::RIGHT_CENTER, slot.reason(), regular(12.5), quiet, width * 0.42);
        y += 48.0;
    }
    let (shown, down) = item(6);
    let bottom = stage.bottom() - 46.0 + down;
    let button = |x: f32| Rect::from_center_size(pos2(stage.center().x + x, bottom), vec2(150.0, 40.0));
    if shown > 0.02 {
        if text_button(ui, button(-81.0), "Other songs", true, shown) {
            out.push(Action::OtherSongs);
        }
        if text_button(ui, button(81.0), "Close", false, shown) {
            out.push(Action::Dj);
        }
        let note = "Chosen on this computer from your own library. Computer voice.";
        let at = pos2(stage.center().x, stage.bottom() - 12.0);
        line(ui.painter(), at, Align2::CENTER_CENTER, note, regular(11.5), t::SECOND.gamma_multiply(shown), 600.0);
    }
}

/// A message that slides up from the player, and back down when it is no longer true.
fn toast(app: &App, ui: &Ui, player: Rect) {
    let (shown, words) = (Id::unique("toast"), Id::unique("toast text"));
    if let Some(notice) = &app.notice {
        ui.data_mut(|data| data.insert_temp(words, notice.to_string()));
    }
    let come = ui.ctx().animate_bool_responsive(shown, app.notice.is_some());
    let Some(text) = ui.data(|data| data.get_temp::<String>(words)).filter(|_| come > 0.01) else { return };
    let mut p = ui.painter().clone();
    p.multiply_opacity(come);
    let galley = p.layout_no_wrap(text, regular(14.0), t::TEXT);
    let size = galley.size() + vec2(48.0, 22.0);
    let rect = Rect::from_center_size(pos2(player.center().x, player.top() - 30.0 + 40.0 * (1.0 - come)), size);
    p.rect(rect, 10.0, t::RAISED, Stroke::new(1.0, t::ACTIVE), StrokeKind::Inside);
    p.circle_filled(rect.left_center() + vec2(18.0, 0.0), 4.0, t::DANGER);
    p.galley(rect.min + vec2(34.0, 11.0), galley, t::TEXT);
}

/// A short confirmation that comes and goes by itself.
fn said(app: &App, ui: &Ui, player: Rect) {
    const STAY: f32 = 3.2;
    let Some((text, at)) = &app.said else { return };
    let gone = at.elapsed().as_secs_f32();
    if gone > STAY + 0.3 {
        return;
    }
    let leave = 1.0 - ((gone - STAY) / 0.25).clamp(0.0, 1.0);
    let come = arrive(ui, *at, 0.0, app.reduced) * leave;
    let left = if gone < STAY { STAY - gone } else { 0.0 };
    ui.ctx().request_repaint_after(Duration::from_secs_f32(left));
    let layer = egui::LayerId::new(egui::Order::Foreground, Id::unique("said"));
    let mut p = ui.painter().clone().with_layer_id(layer);
    p.multiply_opacity(come);
    let galley = p.layout(text.to_string(), regular(14.0), t::TEXT, player.width() - 120.0);
    let size = galley.size() + vec2(54.0, 24.0);
    // Above a message that is there already.
    let bounce = if app.reduced { 1.0 } else { anim::spring(gone * 1.5) };
    let y = player.top() - if app.notice.is_some() { 84.0 } else { 34.0 } + 46.0 * (1.0 - bounce);
    let rect = Rect::from_center_size(pos2(player.center().x, y), size);
    p.rect(rect, 11.0, t::RAISED, Stroke::new(1.0, t::ACTIVE), StrokeKind::Inside);
    t::leaf(&p, rect.left_center() + vec2(20.0, 0.0), 18.0, 0.35, [t::COPPER, t::APRICOT], 1.0);
    p.galley(rect.min + vec2(36.0, 12.0), galley, t::TEXT);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_dates_are_easy_to_read() {
        assert_eq!([0, 999, 1000, 1_234_567].map(grouped), ["0", "999", "1,000", "1,234,567"]);
        let dates = ["1999", "1999-04", "1999-04-21"].map(|date| day(date.parse().unwrap()));
        assert_eq!(dates, ["1999", "Apr 1999", "21 Apr 1999"]);
    }
}
