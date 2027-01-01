//! Who follows somebody, whom they follow, and the button that follows them.

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, Id, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use rustle_core::{Image, Uri};
use rustle_spotify::{Side, Someone, Source, Who};

use crate::anim::{self, arrive};
use crate::app::{Action, App, View, Whose};
use crate::browse::opened;
use crate::flight;
use crate::menu::Menu;
use crate::settings::choice;
use crate::theme::{self as t, Icon, bold, line, regular};
use crate::ui::{Actions, grouped, input_line, layer, portrait, press, right_click, scrolling, text_button};

const EDGE: f32 = 24.0;
const TILE: f32 = 72.0;
const GAP: f32 = 10.0;
/// A tile is at least as wide as this.
const NARROW: f32 = 316.0;
/// Longer lists than this get a field to search them.
const MANY: usize = 12;

/// Where the list begins, with and without what narrows it down.
const TOP: f32 = 112.0;
const TOP_WITH_BAR: f32 = 166.0;

/// How large the plus and the check on the button are.
const SIGN: f32 = 13.0;

/// An artist as somebody to follow.
pub fn star(uri: Uri, name: Arc<str>, images: Arc<[Image]>) -> Someone {
    Someone { who: Who::Artist(uri), name, images, followers: 0 }
}

/// Follows somebody with a small burst, or stops it. Has the same size either way.
pub fn follow_button(app: &App, ui: &Ui, rect: Rect, someone: &Someone, out: &mut Actions) {
    let follows = app.follows(&someone.who);
    let label = format!("{} {}", if follows { "Unfollow" } else { "Follow" }, someone.name);
    let response = press(ui, rect, "follow", &label, 10.0);
    let time = if app.reduced { 0.0 } else { 0.5 };
    let part = ui.ctx().animate_bool_with_time(response.id.with(&someone.who), follows, time);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    let burst = if follows { (part * PI).sin().max(0.0) } else { 0.0 };
    let down = if response.is_pointer_button_down_on() { 1.0 } else { 0.0 };
    let place = rect.expand(1.5 * lit + 2.5 * burst - 3.0 * down);

    let p = ui.painter();
    let ground = t::mix(t::mix(t::RAISED, t::ACTIVE, lit), t::mix(t::RAISED, t::COPPER, 0.20 + 0.08 * lit), part);
    p.rect_filled(place, 10.0, ground);
    // The sign and the word stand in the middle together, and move over when the word changes.
    let size = if rect.height() < 38.0 { 13.0 } else { 14.0 };
    let text = if follows { "Following" } else { "Follow" };
    let word = p.layout_no_wrap(text.into(), bold(size), t::TEXT);
    let wide = SIGN + 8.0 + word.size().x;
    let from = anim::glide(ui, response.id.with(("start", &someone.who)), (rect.width() - wide) / 2.0, app.reduced);
    let sign = pos2(rect.left() + from + SIGN / 2.0, place.center().y);
    // The color spreads from the sign while the button changes.
    if burst > 0.01 {
        let reach = place.width() * (0.3 + 1.1 * part);
        anim::shine(p, place, 10.0, sign, reach, t::COPPER.gamma_multiply(0.75 * burst));
    }
    let edge = Stroke::new(1.0, t::COPPER.gamma_multiply(0.55 * part));
    p.rect_stroke(place, 10.0, edge, StrokeKind::Inside);
    anim::light(ui, place, 10.0, 0.10 * lit);

    let turned = anim::ease_out(part);
    let color = t::mix(t::TEXT, t::APRICOT, turned);
    if turned < 0.99 {
        let plus = t::TEXT.gamma_multiply(1.0 - turned);
        t::turned(p, Icon::Plus, sign, (SIGN - 1.0) * (1.0 - 0.6 * turned), plus, FRAC_PI_2 * turned, 1.0);
    }
    if turned > 0.01 {
        t::icon(p, Icon::Check, sign, SIGN * turned * (1.0 + 0.5 * burst), color.gamma_multiply(turned));
    }
    if burst > 0.01 {
        for i in 0..6 {
            let angle = i as f32 / 6.0 * TAU + 0.3;
            let at = sign + vec2(angle.sin(), -angle.cos()) * (9.0 + 17.0 * part);
            t::leaf(p, at, 9.0, angle, [t::COPPER, t::APRICOT], burst);
        }
    }
    let at = pos2(sign.x + SIGN / 2.0 + 8.0, sign.y - word.size().y / 2.0);
    p.galley_with_override_text_color(at, word, color);
    if response.clicked() {
        out.push(Action::Follow(someone.clone()));
    }
}

/// The same as an entry in a menu. It says the name if the menu is about something else.
pub fn follow_entry(app: &App, menu: &Menu, ui: &mut Ui, someone: &Someone, is_named: bool, out: &mut Actions) {
    let (icon, label) = if app.follows(&someone.who) { (Icon::Close, "Unfollow") } else { (Icon::Plus, "Follow") };
    let label = if is_named { format!("{label} {}", someone.name) } else { label.into() };
    if menu.item(ui, icon, &label) {
        out.push(Action::Follow(someone.clone()));
    }
}

pub fn page(app: &App, ui: &mut Ui, rect: Rect, whose: &Whose, side: Side, out: &mut Actions) {
    let id = Id::unique(("circle", whose, side));
    let area = egui::ScrollArea::vertical().id_salt(id).auto_shrink(false).scroll_source(scrolling(app));
    area.show_viewport(ui, |ui, view| {
        let origin = ui.max_rect().min;
        let wide = rect.width() - 2.0 * EDGE;
        let answer = app.circle(whose, side);
        let all = answer.and_then(|answer| answer.here.as_deref());
        head(app, ui, Rect::from_min_size(origin + vec2(EDGE, 0.0), vec2(wide, TOP)), (whose, side), out);

        let place = Rect::from_min_size(origin + vec2(EDGE, TOP), vec2(wide, 0.0));
        let Some(all) = all else {
            let failed = answer.and_then(|answer| answer.failed.as_deref());
            match failed {
                Some(reason) => {
                    let button = Rect::from_min_size(place.min + vec2(0.0, 40.0), vec2(116.0, 38.0));
                    let at = place.min + vec2(0.0, 12.0);
                    line(ui.painter(), at, Align2::LEFT_CENTER, reason, regular(14.5), t::SECOND, wide);
                    if text_button(ui, button, "Try again", true, 1.0) {
                        out.push(Action::RetryPeople);
                    }
                }
                None => waiting(ui, place),
            }
            return ui.set_height(rect.height());
        };
        if all.is_empty() {
            nobody(ui, Rect::from_min_max(place.min, rect.max), whose.is_none(), side);
            return ui.set_height(rect.height());
        }
        let (shown, top) = narrow(app, ui, place, id, all);
        let columns = (((wide + GAP) / (NARROW + GAP)) as usize).max(1);
        let step = vec2((wide + GAP) / columns as f32, TILE + GAP);
        // Some have thousands of followers. Only those on screen are drawn, and one more row
        // on each side, so that the keyboard can go on.
        let row = |y: f32| ((y - top) / step.y).max(0.0) as usize;
        let last = ((row(view.bottom()) + 2) * columns).min(shown.len());
        let on_screen = (row(view.top()).saturating_sub(1) * columns).min(last)..last;
        for index in on_screen {
            let at = vec2((index % columns) as f32 * step.x, top - TOP + (index / columns) as f32 * step.y);
            let place = Rect::from_min_size(place.min + at, step - Vec2::splat(GAP));
            tile(app, ui, place, shown[index], index, out);
        }
        if shown.is_empty() {
            let at = pos2(place.left(), origin.y + top + 14.0);
            line(ui.painter(), at, Align2::LEFT_CENTER, "Nobody here has that name.", regular(14.5), t::SECOND, wide);
        }
        ui.set_height(top + shown.len().div_ceil(columns) as f32 * step.y + 16.0);
    });
}

fn head(app: &App, ui: &Ui, place: Rect, (whose, side): (&Whose, Side), out: &mut Actions) {
    let bar = Rect::from_min_size(pos2(place.right() - 236.0, place.top() + 28.0), vec2(236.0, 38.0));
    let chosen = usize::from(side == Side::Following);
    if let Some(other) = choice(app, ui, bar, "list", &["Followers", "Following"], chosen) {
        let side = if other == 1 { Side::Following } else { Side::Followers };
        out.push(Action::Open(View::Circle(whose.clone(), side)));
    }
    let at = place.min + vec2(0.0, 44.0);
    let room = bar.left() - at.x - 16.0;
    let title = if side == Side::Followers { "Followers" } else { "Following" };
    line(ui.painter(), at, Align2::LEFT_CENTER, title, bold(34.0), t::TEXT, room);
    let about = summary(app, whose, side);
    line(ui.painter(), at + vec2(0.0, 34.0), Align2::LEFT_CENTER, &about, regular(14.5), t::SECOND, place.width());
}

/// What the line below the title says about a list.
pub fn summary(app: &App, whose: &Whose, side: Side) -> String {
    let answer = app.circle(whose, side);
    let Some(all) = answer.and_then(|answer| answer.here.as_deref()) else {
        // Below, there is the reason, and nothing is on its way.
        let is_failed = answer.is_some_and(|answer| answer.failed.is_some());
        return if is_failed { String::new() } else { "One moment ...".into() };
    };
    let (profile, name) = match whose {
        None => (app.profile.as_ref(), None),
        Some(_) if all.is_empty() => return String::new(), // It may only be hidden.
        Some(account) => {
            let profile = app.person(account).and_then(|answer| answer.here.as_ref());
            let name = profile.map(|profile| profile.name.as_str());
            (profile, Some(name.or_else(|| Some(&*app.glimpse(account)?.name)).unwrap_or("Somebody")))
        }
    };
    let total = profile.and_then(|profile| if side == Side::Followers { profile.followers } else { profile.following });
    let here = all.len() as u64;
    match total {
        Some(total) if app.is_cut(whose, side) && total > here => {
            return format!("{}. These are {} of them.", all_told(name, side, &grouped(total)), grouped(here));
        }
        // There may be more, but nobody has said how many.
        None if app.is_cut(whose, side) => return all_told(name, side, &format!("at least {}", grouped(here))),
        _ => {}
    }
    // Those who were just left are still in the list, but no longer followed.
    let counts = |one: &&Someone| side == Side::Followers || whose.is_some() || app.follows(&one.who);
    let artists = all.iter().filter(counts).filter(|one| matches!(one.who, Who::Artist(_))).count();
    told(name, side, artists, all.iter().filter(counts).count() - artists)
}

/// The same for a list of which Spotify only shows the beginning.
fn all_told(name: Option<&str>, side: Side, total: &str) -> String {
    match (side, name) {
        (Side::Followers, name) => {
            format!("{} people follow {}", total.replacen("at", "At", 1), name.unwrap_or("you"))
        }
        (Side::Following, None) => format!("You follow {total} artists and people"),
        (Side::Following, Some(name)) => format!("{name} follows {total} artists and people"),
    }
}

/// The list in one sentence. Without a name, it is the one of the listener.
fn told(name: Option<&str>, side: Side, artists: usize, people: usize) -> String {
    let count = |count: usize, one: &str, more: &str| {
        (count > 0).then(|| format!("{} {}", grouped(count as u64), if count == 1 { one } else { more }))
    };
    if side == Side::Followers {
        let all = count(artists + people, "person follows", "people follow").unwrap_or_else(|| "Nobody follows".into());
        return format!("{all} {}", name.unwrap_or("you"));
    }
    let all = [count(artists, "artist", "artists"), count(people, "person", "people")];
    let all: Vec<String> = all.into_iter().flatten().collect();
    let all = if all.is_empty() { "nobody".into() } else { all.join(" and ") };
    match name {
        None => format!("You follow {all}"),
        Some(name) => format!("{name} follows {all}"),
    }
}

/// Lets the listener narrow the list down. Returns what is left and where it begins.
fn narrow<'a>(app: &App, ui: &mut Ui, place: Rect, id: Id, all: &'a [Someone]) -> (Vec<&'a Someone>, f32) {
    let is_artist = |one: &Someone| matches!(one.who, Who::Artist(_));
    let is_mixed = all.iter().any(is_artist) && !all.iter().all(is_artist);
    if !is_mixed && all.len() <= MANY {
        return (all.iter().collect(), TOP);
    }
    let bar = Rect::from_min_size(place.min + vec2(0.0, 2.0), vec2(258.0, 38.0));
    let mut kind = ui.data(|data| data.get_temp::<usize>(id)).unwrap_or(0);
    if !is_mixed {
        kind = 0;
    } else if let Some(other) = choice(app, ui, bar, "in this list", &["All", "Artists", "People"], kind) {
        kind = other;
        ui.data_mut(|data| data.insert_temp(id, kind));
    }
    // Without the field, nothing from an earlier search counts.
    let mut wanted = String::new();
    if all.len() > MANY {
        wanted = ui.data(|data| data.get_temp::<String>(id)).unwrap_or_default();
        let left = if is_mixed { bar.right() + 12.0 } else { bar.left() };
        let field = Rect::from_min_max(pos2(left, bar.top()), pos2((left + 280.0).min(place.right()), bar.bottom()));
        input_line(ui, field, "find somebody", &mut wanted, "Find somebody", Icon::Search);
        ui.data_mut(|data| data.insert_temp(id, wanted.clone()));
    }
    let wanted = wanted.trim().to_lowercase();
    let fits = |one: &&Someone| {
        let is_kind = kind == 0 || (kind == 1) == is_artist(one);
        is_kind && (wanted.is_empty() || one.name.to_lowercase().contains(&wanted))
    };
    (all.iter().filter(fits).collect(), TOP_WITH_BAR)
}

fn waiting(ui: &Ui, place: Rect) {
    let columns = (((place.width() + GAP) / (NARROW + GAP)) as usize).max(1);
    let step = vec2((place.width() + GAP) / columns as f32, TILE + GAP);
    let time = ui.input(|input| input.time);
    for i in 0..4 * columns {
        let at = place.min + vec2((i % columns) as f32 * step.x, (i / columns) as f32 * step.y);
        anim::waiting(ui.painter(), Rect::from_min_size(at, step - Vec2::splat(GAP)), 12.0, time);
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
}

fn nobody(ui: &Ui, place: Rect, is_you: bool, side: Side) {
    let (title, about) = match (side, is_you) {
        (Side::Followers, true) => ("Nobody yet", "Share your profile, and your friends can follow you."),
        (Side::Following, true) => ("Nobody yet", "Press Follow on the page of an artist, and they appear here."),
        (_, false) => ("Nobody to see here", "The list is empty, or it is kept private."),
    };
    let at = place.center() - vec2(0.0, 40.0);
    anim::glow(ui.painter(), at - vec2(0.0, 44.0), 90.0, t::COPPER.gamma_multiply(0.20));
    t::icon(ui.painter(), Icon::People, at - vec2(0.0, 44.0), 46.0, t::COPPER);
    line(ui.painter(), at + vec2(0.0, 12.0), Align2::CENTER_CENTER, title, bold(21.0), t::TEXT, place.width() - 40.0);
    let below = at + vec2(0.0, 40.0);
    line(ui.painter(), below, Align2::CENTER_CENTER, about, regular(14.0), t::SECOND, place.width() - 40.0);
}

fn tile(app: &App, ui: &mut Ui, place: Rect, someone: &Someone, index: usize, out: &mut Actions) {
    const FACE: f32 = 48.0;
    let come = arrive(ui, app.view_at, 0.04 + 0.025 * index.min(16) as f32, app.reduced);
    let ui = &mut layer(ui, ("someone", &someone.who), come);
    let response = press(ui, place, "open", &someone.name, 12.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), ui.rect_contains_pointer(place));
    let place = place.translate(vec2(0.0, 18.0 * (1.0 - come)));
    ui.painter().rect_filled(place, 12.0, Color32::WHITE.gamma_multiply(0.04 + 0.035 * lit));
    anim::light(ui, place, 12.0, 0.09 * lit);
    let face = Rect::from_center_size(pos2(place.left() + 36.0, place.center().y), Vec2::splat(FACE + 2.0 * lit));
    portrait(app, ui, face, 25, Some((&someone.name, &someone.images)), out);

    let is_you = app.is_me(&someone.who);
    let button = Rect::from_center_size(pos2(place.right() - 66.0, place.center().y), vec2(108.0, 34.0));
    if !is_you {
        follow_button(app, ui, button, someone, out);
    }
    let at = pos2(face.right() + 12.0 + 2.0 * lit, place.center().y);
    let room = if is_you { place.right() - 14.0 } else { button.left() - 12.0 } - at.x;
    let about = match &someone.who {
        _ if is_you => "That is you".into(),
        Who::Artist(_) => "Artist".into(),
        Who::Person(_) => match someone.followers {
            0 => "Person".into(),
            1 => "1 follower".into(),
            count => format!("{} followers", grouped(count)),
        },
    };
    line(ui.painter(), at - vec2(0.0, 9.0), Align2::LEFT_CENTER, &someone.name, bold(14.5), t::TEXT, room);
    line(ui.painter(), at + vec2(0.0, 10.5), Align2::LEFT_CENTER, &about, regular(12.5), t::MUTED, room);
    if response.clicked() {
        let mut songs = None;
        if let Who::Artist(uri) = someone.who {
            flight::depart(ui, &Source::Item(uri), &someone.name, &someone.images, face, FACE / 2.0);
            songs = Some(Source::Item(uri));
        }
        opened(ui, songs);
        out.push(Action::Open(app.page_of(&someone.who)));
    }
    right_click(ui, &response, place, |ui| {
        let menu = Menu::begin(ui, 210.0);
        if let Who::Artist(uri) = someone.who
            && menu.item(ui, Icon::Play, "Play")
        {
            out.push(Action::PlayAll(Source::Item(uri)));
        }
        if menu.item(ui, Icon::Person, "Open the page") {
            out.push(Action::Open(app.page_of(&someone.who)));
        }
        if !is_you {
            follow_entry(app, &menu, ui, someone, false, out);
        }
        menu.gap(ui);
        share(&menu, ui, someone, out);
    });
}

/// The entries for telling others about somebody.
pub fn share(menu: &Menu, ui: &mut Ui, someone: &Someone, out: &mut Actions) {
    let link = someone.who.web_url();
    if menu.item(ui, Icon::Link, "Copy link") {
        out.push(Action::Copy(link.clone(), "Link copied"));
    }
    if menu.item(ui, Icon::Copy, "Copy name and link") {
        out.push(Action::Copy(format!("{}\n{link}", someone.name), "Name and link copied"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_that_is_on_its_way_says_nothing_yet() {
        let folder = std::env::temp_dir().join("rustle-tests-without-files");
        let app = App::new(&egui::Context::default(), folder, true);
        assert_eq!(summary(&app, &Some("person4".into()), Side::Followers), "One moment ...");
    }

    #[test]
    fn a_list_in_one_sentence() {
        let own = |side, artists, people| told(None, side, artists, people);
        assert_eq!(own(Side::Followers, 0, 1), "1 person follows you");
        assert_eq!(own(Side::Followers, 0, 1204), "1,204 people follow you");
        assert_eq!(own(Side::Followers, 0, 0), "Nobody follows you");
        assert_eq!(own(Side::Following, 7, 1), "You follow 7 artists and 1 person");
        assert_eq!(own(Side::Following, 0, 0), "You follow nobody");
        assert_eq!(told(Some("Mira"), Side::Following, 1, 0), "Mira follows 1 artist");
        assert_eq!(told(Some("Mira"), Side::Followers, 0, 2), "2 people follow Mira");
        assert_eq!(all_told(Some("Mira"), Side::Followers, "44,043"), "44,043 people follow Mira");
        assert_eq!(all_told(None, Side::Followers, "at least 1,000"), "At least 1,000 people follow you");
        assert_eq!(all_told(None, Side::Following, "2,310"), "You follow 2,310 artists and people");
    }
}
