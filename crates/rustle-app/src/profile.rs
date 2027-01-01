//! The page of a person: what everybody on Spotify can see, and on the listener's own page
//! also what only they do.

use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, FontId, Id, Rect, Stroke, Ui, Vec2, pos2, vec2};
use rustle_core::{Artist, Image};
use rustle_spotify::{Account, Listed, Profile, Side, Someone, Source, Span, Who};

use crate::anim::{self, arrive};
use crate::app::{Action, App, CoverState, View, Whose, picture};
use crate::browse::{Card, Look, shelf};
use crate::chooser::{dropped, invite_file};
use crate::circle::{self, follow_button};
use crate::flight;
use crate::menu::Menu;
use crate::statistics::favourites;
use crate::theme::{self as t, Icon, bold, heavy, line, regular};
use crate::ui::{Actions, grouped, layer, link, portrait, press, right_click, scrolling, text_button};

const HEADER: f32 = 232.0;
const FACE: f32 = 172.0;
/// Where the large picture is, as long as it can be seen.
const LARGE: &str = "large face place";

/// The listener's picture. People are always round.
pub fn face(app: &App, ui: &Ui, rect: Rect, out: &mut Actions) {
    let you = app.profile.as_ref().map(|profile| (&*profile.name, &*profile.images));
    portrait(app, ui, rect, (rect.width() / 2.0).min(255.0) as u8, you, out);
}

/// The color of the listener's picture.
pub fn color(app: &App, ui: &Ui, size: f32) -> Color32 {
    color_of(app, ui, app.profile.as_ref().map(|profile| &*profile.images).unwrap_or_default(), size)
}

fn color_of(app: &App, ui: &Ui, images: &[Image], size: f32) -> Color32 {
    let url = picture(images, size * ui.ctx().pixels_per_point());
    match url.and_then(|url| app.covers.get(&url)) {
        Some(CoverState::Ready(_, color, _)) => *color,
        _ => t::RUST,
    }
}

/// The picture at its place, or on its way there, with what is happening to it.
fn live_face(app: &App, ui: &mut Ui, place: Rect, out: &mut Actions) {
    match flight::face(app, ui, place) {
        None => face(app, ui, place, out),
        Some(now) => {
            // It waits for the picture that is still in the air.
            ui.painter().circle_filled(place.center(), place.width() / 2.0, t::RAISED);
            face(app, &flight::sky(ui), now, out);
        }
    }
    let radius = place.width() / 2.0;
    if app.face.is_sending() {
        anim::orbit(ui, place.center(), radius + 3.5, t::COPPER);
    }
    let part = app.face.taken_at.map_or(1.0, |at| at.elapsed().as_secs_f32() / 0.8);
    if part < 1.0 && !app.reduced {
        anim::ripple(ui, place, radius, 0.35 * radius + 8.0, t::APRICOT, part);
        ui.ctx().request_repaint();
    }
}

/// The picture at the top right, which leads to the page.
pub fn button(app: &App, ui: &mut Ui, center: egui::Pos2, out: &mut Actions) {
    const LABEL: &str = "Your profile";
    let place = Rect::from_center_size(center, Vec2::splat(34.0));
    let is_open = *app.view() == View::Profile && !app.dj.swoosh.is_open();
    let response = press(ui, place, "account", LABEL, 17.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered() || is_open);
    let ring = Stroke::new(2.0 * lit, t::COPPER.gamma_multiply(lit));
    let down = if response.is_pointer_button_down_on() { 1.5 } else { 0.0 };
    // A picture on its way to the page does not stop here.
    match is_open {
        true => face(app, ui, place.shrink(down), out),
        false => live_face(app, ui, place.shrink(down), out),
    }
    match &app.account {
        Account::Connecting => anim::orbit(ui, center, 20.0, t::COPPER),
        _ if !app.face.is_sending() => {
            ui.painter().circle_stroke(center, 17.0 + 3.5 * lit, ring);
        }
        _ => {}
    }
    let about = match &app.account {
        Account::Connecting => "Connecting to Spotify ...",
        Account::Offline(reason) => {
            let sign = center + vec2(12.0, 12.0);
            ui.painter().circle_filled(sign, 6.5, t::WINDOW);
            ui.painter().circle_filled(sign, 4.5, t::DANGER);
            reason
        }
        _ => LABEL,
    };
    if response.clicked() {
        // It flies to the page, and back when the page closes, unless it was scrolled away.
        let from = if is_open { ui.data(|data| data.get_temp::<Rect>(Id::unique(LARGE))) } else { Some(place) };
        if let Some(from) = from {
            flight::send_face(ui.ctx(), from);
        }
        out.push(Action::Toggle(View::Profile));
    }
    right_click(ui, &response, place, |ui| {
        let menu = Menu::begin(ui, 216.0);
        if menu.item(ui, Icon::Person, "Your profile") {
            out.push(Action::Open(View::Profile));
        }
        if menu.item(ui, Icon::Picture, "Change picture ...") {
            out.push(Action::ChooseFace);
        }
        circles(&menu, ui, out);
        menu.gap(ui);
        leave(&menu, ui, out);
    });
    response.on_hover_text(about);
}

/// The entries for the lists of those who follow each other.
fn circles(menu: &Menu, ui: &mut Ui, out: &mut Actions) {
    for (side, icon, label) in
        [(Side::Followers, Icon::People, "Your followers"), (Side::Following, Icon::Check, "Who you follow")]
    {
        if menu.item(ui, icon, label) {
            out.push(Action::Open(View::Circle(None, side)));
        }
    }
}

/// The entries about the account at the end of a menu.
fn leave(menu: &Menu, ui: &mut Ui, out: &mut Actions) {
    if menu.item(ui, Icon::Tune, "Settings") {
        out.push(Action::Open(View::Settings));
    }
    if menu.danger(ui, Icon::Leave, "Sign out") {
        out.push(Action::SignOut);
    }
}

/// Whose page is on screen, and what is known about them.
struct Owner<'a> {
    whose: Whose,
    profile: Option<&'a Profile>,
    /// Why the last try to read it did not work.
    failed: Option<&'a str>,
}

impl<'a> Owner<'a> {
    fn new(app: &'a App, whose: &Whose) -> Self {
        let (profile, failed) = match whose {
            None => (app.profile.as_ref(), app.face.failed.as_deref()),
            Some(account) => {
                let answer = app.person(account);
                (answer.and_then(|it| it.here.as_ref()), answer.and_then(|it| it.failed.as_deref()))
            }
        };
        Self { whose: whose.clone(), profile, failed }
    }

    fn is_you(&self) -> bool {
        self.whose.is_none()
    }
}

/// `whose` is `None` for the listener's own page.
pub fn page(app: &App, ui: &mut Ui, rect: Rect, whose: &Whose, out: &mut Actions) {
    let owner = &Owner::new(app, whose);
    if let Some(file) = dropped(ui).filter(|_| app.chooser.is_none() && owner.is_you()) {
        out.push(Action::Photo(file));
    }
    ui.data_mut(|data| data.remove::<Rect>(Id::unique(LARGE)));
    let id = ("profile", whose);
    let area = egui::ScrollArea::vertical().id_salt(id).auto_shrink(false).scroll_source(scrolling(app));
    area.show_viewport(ui, |ui, view| {
        let origin = ui.max_rect().min;
        let scrolled = if app.reduced { 0.0 } else { view.top().max(0.0) };
        header(app, ui, Rect::from_min_size(origin, vec2(rect.width(), HEADER)), scrolled, owner, out);
        let wide = (rect.width() - 48.0).min(1240.0);
        let mut y = origin.y + HEADER + 12.0;
        if owner.is_you() {
            y = month(app, ui, Rect::from_min_size(pos2(origin.x + 24.0, y), vec2(wide, 0.0)), out) + 26.0;
        }
        let shelves = owner.profile.map(|profile| shelves(app, profile, owner.is_you())).unwrap_or_default();
        if !owner.is_you() && owner.profile.is_some() && shelves.iter().all(|(.., cards)| cards.is_empty()) {
            let place = Rect::from_min_size(pos2(origin.x + 24.0, y), vec2(wide, 150.0));
            let (p, at) = (ui.painter(), place.center());
            t::icon(p, Icon::Person, at - vec2(0.0, 34.0), 30.0, t::MUTED);
            let text = "Nothing on this profile is public.";
            line(p, at + vec2(0.0, 6.0), Align2::CENTER_CENTER, text, regular(14.5), t::SECOND, wide);
            y = place.bottom();
        }
        for (title, about, cards) in shelves {
            let place = Rect::from_min_size(pos2(origin.x + 12.0, y), vec2(wide + 24.0, 0.0));
            y += shelf(app, ui, place, title, about, &cards, out);
        }
        ui.set_height(y - origin.y + 20.0);
    });
}

fn header(app: &App, ui: &mut Ui, rect: Rect, scrolled: f32, owner: &Owner, out: &mut Actions) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    // Whoever was in a list a moment ago is known a little already.
    let known = owner.whose.as_ref().filter(|_| owner.profile.is_none());
    let known = known.and_then(|account| app.glimpse(account)).map(|one| (&*one.name, &*one.images));
    let look = owner.profile.map(|profile| (&*profile.name, &*profile.images)).or(known);
    let images = look.map(|(_, images)| images).unwrap_or_default();
    let tint = glide(app, ui, &owner.whose, color_of(app, ui, images, FACE));
    anim::shade(ui.painter(), rect, 14.0, t::behind_words(t::mix(tint, t::PANEL, 0.20)));
    // Stays behind a little and fades while the rest moves over it, like on every page.
    let rect = rect.translate(vec2(0.0, 0.28 * scrolled));
    let ui = &mut layer(ui, "head", 1.0 - (scrolled - 20.0).max(0.0) / 170.0);
    let art = Rect::from_min_size(rect.min + vec2(30.0, 30.0), Vec2::splat(FACE));
    anim::glow(ui.painter(), art.center(), FACE * 0.72, t::mix(tint, t::TEXT, 0.12).gamma_multiply(0.40));
    if owner.is_you() {
        large_face(app, ui, art, out);
    } else {
        ui.painter().circle_filled(art.center(), FACE / 2.0 + 4.0, Color32::from_black_alpha(60));
        portrait(app, ui, art, (FACE / 2.0) as u8, look, out);
    }

    let at = art.right_top() + vec2(28.0, 0.0);
    let width = rect.right() - at.x - 24.0;
    let words = |ui: &Ui, y: f32, delay: f32, text: &str, font: FontId, color: Color32| {
        let come = arrive(ui, app.view_at, delay, app.reduced);
        let at = at + vec2(16.0 * (1.0 - come), y);
        line(ui.painter(), at, Align2::LEFT_CENTER, text, font, color.gamma_multiply(come), width);
    };
    words(ui, 22.0, 0.04, "Profile", bold(13.0), t::SECOND);
    let Some(profile) = owner.profile else {
        let (name, text, action) = match &owner.whose {
            None => ("You", "Your profile is on its way ...", Action::RetryProfile),
            Some(_) => (known.map_or("Somebody", |(name, _)| name), "One moment ...", Action::RetryPeople),
        };
        words(ui, 62.0, 0.08, name, fitting(ui, name, width), t::TEXT);
        // A reason may need two lines. They end above the button.
        let text = ui.painter().layout(owner.failed.unwrap_or(text).into(), regular(14.0), t::SECOND, width);
        let first = text.rows.first().map_or(0.0, |row| row.height());
        let top = if text.rows.len() > 1 { 88.0 } else { 104.0 - first / 2.0 };
        ui.painter().galley(at + vec2(0.0, top), text, t::SECOND);
        let button = Rect::from_min_size(at + vec2(0.0, FACE - 44.0), vec2(108.0, 40.0));
        if owner.failed.is_some() && text_button(ui, button, "Try again", true, 1.0) {
            out.push(action);
        }
        return;
    };
    words(ui, 62.0, 0.08, &profile.name, fitting(ui, &profile.name, width), t::TEXT);
    counts(app, ui, Rect::from_min_size(at + vec2(0.0, 104.0), vec2(width, 0.0)), owner, profile, out);
    let place = rect.with_min_x(at.x).with_min_y(art.bottom() - 44.0);
    match &owner.whose {
        None => buttons(ui, profile, place, out),
        Some(account) => buttons_for(app, ui, account, profile, place, out),
    }
}

/// How many follow them and so on. Whoever that is can be seen with a click.
fn counts(app: &App, ui: &Ui, place: Rect, owner: &Owner, profile: &Profile, out: &mut Actions) {
    let come = arrive(ui, app.view_at, 0.12, app.reduced);
    let color = t::SECOND.gamma_multiply(come);
    let mut x = place.left() + 16.0 * (1.0 - come);
    let facts = facts(profile, owner.is_you());
    if facts.is_empty() {
        let text = "On Spotify";
        line(ui.painter(), pos2(x, place.top()), Align2::LEFT_CENTER, text, regular(14.0), color, place.width());
    }
    for (i, (text, side)) in facts.iter().enumerate() {
        let room = place.right() - x;
        let font = if side.is_some() { bold(14.0) } else { regular(14.0) };
        let wide = ui.painter().layout_no_wrap(text.to_string(), font.clone(), color).size().x;
        // Better one less than half of one.
        if i > 0 && wide + 14.0 > room {
            break;
        }
        if i > 0 {
            let dot = line(ui.painter(), pos2(x, place.top()), Align2::LEFT_CENTER, "·", regular(14.0), color, room);
            x = dot.right() + 9.0;
        }
        let to = side.map(|side| View::Circle(owner.whose.clone(), side));
        x = link(ui, ("fact", i), pos2(x, place.top()), text, font, color, place.right() - x, to, out).right() + 9.0;
    }
}

/// The largest letters with which a name still fits.
fn fitting(ui: &Ui, name: &str, width: f32) -> FontId {
    let fits = |size: &f32| ui.painter().layout_no_wrap(name.into(), heavy(*size), t::TEXT).size().x <= width;
    heavy([46.0, 38.0, 30.0].into_iter().find(fits).unwrap_or(24.0))
}

/// What everybody can count, and the list that is behind a number. Whatever is not there is
/// not mentioned, but listeners always find the way to their own lists.
fn facts(profile: &Profile, is_you: bool) -> Vec<(String, Option<Side>)> {
    let count = |count: Option<u64>, one: &str, more: &str, side: Option<Side>| {
        let is_always = is_you && side.is_some();
        let count = count.or(is_always.then_some(0)).filter(|count| *count > 0 || is_always)?;
        Some((format!("{} {}", grouped(count), if count == 1 { one } else { more }), side))
    };
    let facts = [
        count(profile.followers, "follower", "followers", Some(Side::Followers)),
        count(profile.following, "following", "following", Some(Side::Following)),
        count(profile.total, "public playlist", "public playlists", None),
    ];
    facts.into_iter().flatten().collect()
}

/// What to do on the page of somebody else.
fn buttons_for(app: &App, ui: &mut Ui, account: &Arc<str>, profile: &Profile, place: Rect, out: &mut Actions) {
    let someone = Someone {
        who: Who::Person(account.clone()),
        name: profile.name.as_str().into(),
        images: profile.images.clone(),
        followers: profile.followers.unwrap_or(0),
    };
    let follow = Rect::from_min_size(place.min, vec2(126.0, 40.0));
    follow_button(app, ui, follow, &someone, out);
    let share = sign(ui, follow.right_center() + vec2(32.0, 0.0), Icon::Share, "Share this profile");
    egui::Popup::menu(&share).show(|ui| {
        let menu = Menu::begin(ui, 210.0);
        circle::share(&menu, ui, &someone, out);
    });
}

/// A sign that opens a menu.
fn sign(ui: &Ui, center: egui::Pos2, icon: Icon, label: &str) -> egui::Response {
    let rect = Rect::from_center_size(center, Vec2::splat(36.0));
    let response = press(ui, rect, label, label, 10.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    ui.painter().rect_filled(rect, 10.0, t::HOVER.gamma_multiply(lit));
    t::icon(ui.painter(), icon, rect.center(), 18.0, t::mix(t::SECOND, t::TEXT, lit));
    response
}

fn buttons(ui: &mut Ui, profile: &Profile, place: Rect, out: &mut Actions) {
    let mut x = place.left();
    if profile.is_fixed {
        let at = pos2(x, place.top() + 20.0);
        let text = "This account cannot change its picture.";
        let room = place.width() - 100.0;
        x = line(ui.painter(), at, Align2::LEFT_CENTER, text, regular(13.0), t::SECOND, room).right();
    } else {
        let change = Rect::from_min_size(pos2(x, place.top()), vec2(144.0, 40.0));
        if text_button(ui, change, "Change picture", true, 1.0) {
            out.push(Action::ChooseFace);
        }
        x += 144.0;
    }
    let mut next = |icon: Icon, label: &str| {
        x += 42.0;
        sign(ui, pos2(x - 10.0, place.top() + 20.0), icon, label)
    };
    if !profile.link.is_empty() {
        egui::Popup::menu(&next(Icon::Share, "Share your profile")).show(|ui| {
            let menu = Menu::begin(ui, 210.0);
            if menu.item(ui, Icon::Link, "Copy link") {
                out.push(Action::Copy(profile.link.clone(), "Link copied"));
            }
            if menu.item(ui, Icon::Copy, "Copy name and link") {
                out.push(Action::Copy(format!("{}\n{}", profile.name, profile.link), "Name and link copied"));
            }
        });
    }
    egui::Popup::menu(&next(Icon::More, "More for your account")).show(|ui| {
        let menu = Menu::begin(ui, 200.0);
        circles(&menu, ui, out);
        menu.gap(ui);
        leave(&menu, ui, out);
    });
}

/// The large picture. A press opens the window for choosing another one.
fn large_face(app: &App, ui: &mut Ui, art: Rect, out: &mut Actions) {
    if ui.clip_rect().contains_rect(art.shrink(FACE / 4.0)) {
        ui.data_mut(|data| data.insert_temp(Id::unique(LARGE), art));
    }
    ui.painter().circle_filled(art.center(), FACE / 2.0 + 4.0, Color32::from_black_alpha(60));
    live_face(app, ui, art, out);
    if app.profile.as_ref().is_none_or(|profile| profile.is_fixed) {
        return;
    }
    let response = press(ui, art, "picture", "Change your picture", FACE / 2.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    if lit > 0.01 {
        ui.painter().circle_filled(art.center(), FACE / 2.0, Color32::from_black_alpha(150).gamma_multiply(lit));
        let at = art.center() - vec2(0.0, 6.0 + 6.0 * lit);
        t::icon(ui.painter(), Icon::Picture, at, 36.0, t::TEXT.gamma_multiply(lit));
        let below = art.center() + vec2(0.0, 32.0 - 6.0 * lit);
        let color = t::TEXT.gamma_multiply(lit);
        line(ui.painter(), below, Align2::CENTER_CENTER, "Change picture", bold(13.5), color, FACE);
    }
    if app.chooser.is_none() {
        invite_file(ui, art);
    }
    if response.clicked() {
        out.push(Action::ChooseFace);
    }
}

/// Another picture changes the color of the page slowly.
fn glide(app: &App, ui: &Ui, whose: &Whose, to: Color32) -> Color32 {
    let id = Id::unique(("profile tint", whose));
    let part = |i: usize| {
        anim::glide(ui, id.with(i), f32::from(to.to_array()[i]), app.reduced).round().clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(part(0), part(1), part(2))
}

/// The favourites of the last weeks. Returns where they end.
fn month(app: &App, ui: &mut Ui, place: Rect, out: &mut Actions) -> f32 {
    let at = place.min + vec2(0.0, 18.0);
    let title = line(ui.painter(), at, Align2::LEFT_CENTER, "Your last 4 weeks", bold(21.0), t::TEXT, place.width());
    let beside = pos2(title.right() + 14.0, at.y + 2.0);
    let room = place.right() - 140.0 - beside.x;
    line(ui.painter(), beside, Align2::LEFT_CENTER, "Only you see this", regular(13.0), t::MUTED, room);
    let button = Rect::from_min_size(pos2(place.right() - 118.0, place.top() + 2.0), vec2(118.0, 32.0));
    if text_button(ui, button, "All statistics", false, 1.0) {
        out.push(Action::Open(View::Stats));
    }
    favourites(app, ui, place, place.top() + 50.0, Span::Weeks, out)
}

/// What stands on the profile for everybody.
fn shelves(app: &App, profile: &Profile, is_you: bool) -> Vec<(&'static str, &'static str, Vec<Card>)> {
    let playlist = |listed: &Listed| {
        // The library knows sooner that a playlist has a new name or picture.
        let own = app.playlist(listed.uri);
        let name = own.map(|own| &own.name).filter(|name| !name.is_empty()).unwrap_or(&listed.name);
        let images = own.map(|own| &own.images).filter(|images| !images.is_empty()).unwrap_or(&listed.images);
        Card {
            name: name.to_string(),
            about: match listed.followers {
                0 => "Playlist".into(),
                1 => "1 follower".into(),
                count => format!("{} followers", grouped(count)),
            },
            images: images.clone(),
            source: Source::Item(listed.uri),
            look: Look::Plain,
        }
    };
    let artist = |someone: &Someone| match someone.who {
        Who::Artist(uri) => {
            Some(Card::artist(&Artist { uri, name: someone.name.clone(), images: someone.images.clone() }))
        }
        Who::Person(_) => None,
    };
    let about = if is_you { "Everyone can see these" } else { "" };
    let follows = profile.follows.iter().flatten().filter_map(artist).collect();
    vec![
        ("Public playlists", about, profile.playlists.iter().map(playlist).collect()),
        ("Recently played artists", about, profile.recent.iter().map(Card::artist).collect()),
        ("Artists you follow", "", follows),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_can_be_read_on_every_color() {
        let light = |color: Color32| {
            let color = egui::Rgba::from(color);
            0.2126 * color.r() + 0.7152 * color.g() + 0.0722 * color.b() + 0.05
        };
        for color in [Color32::WHITE, Color32::YELLOW, Color32::RED, Color32::GREEN, Color32::BLUE, t::RUST] {
            let ground = t::behind_words(color);
            assert!(ground.is_opaque() && light(t::SECOND) / light(ground) > 3.0, "{color:?} {ground:?}");
        }
        assert_eq!(t::behind_words(t::PANEL), t::PANEL);
    }

    #[test]
    fn only_mentions_what_is_there() {
        let mut profile = Profile { followers: Some(1), following: Some(0), total: Some(1200), ..Profile::default() };
        let words = |profile: &Profile, is_you| facts(profile, is_you).into_iter().map(|it| it.0).collect::<Vec<_>>();
        assert_eq!(words(&profile, false), ["1 follower", "1,200 public playlists"]);
        (profile.followers, profile.total) = (None, Some(0));
        assert_eq!(words(&profile, false), [""; 0]);
        assert_eq!(words(&profile, true), ["0 followers", "0 following"], "that is where the lists are");
    }
}
