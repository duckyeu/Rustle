//! Home and Discover: the pages for deciding what to play.

use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use rustle_core::{AlbumRef, Artist, Image};
use rustle_spotify::Source;

use crate::anim::{self, arrive};
use crate::app::{Action, App, CoverState, RECENTLY, View, now, picture};
use crate::charts::Motion;
use crate::discover::{PICKS, ago};
use crate::flight;
use crate::lyrics::glass;
use crate::moods;
use crate::sky;
use crate::statistics;
use crate::theme::{self as t, Icon, bold, heavy, line, regular};
use crate::ui::{
    Actions, CARD, SongLine, card_menu, cover, layer, press, right_click, scrolling, shaped_cover, song_line,
    text_button,
};

/// Height of a card, and of a shelf with its title.
pub const TALL: f32 = CARD + 72.0;
const SHELF: f32 = TALL + 66.0;
const STEP: f32 = CARD + 28.0;

pub struct Card {
    pub name: String,
    pub about: String,
    pub images: Arc<[Image]>,
    pub source: Source,
    pub look: Look,
}

/// What a card looks like, so that rows with different things can be told apart.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Look {
    #[default]
    Plain,
    /// People are round.
    Round,
    /// A record that looks out behind the cover, for radios.
    Record,
    /// More covers behind the first one, for mixes.
    Stack,
}

impl Card {
    /// A page of which only the name is known.
    pub fn named(name: &str, source: Source) -> Self {
        Self { name: name.into(), about: String::new(), images: Arc::default(), source, look: Look::Plain }
    }

    pub fn album(album: &AlbumRef) -> Option<Self> {
        let artist = album.artists.first().map(|artist| artist.name.to_string()).unwrap_or_default();
        let about = match album.released {
            Some(date) => {
                format!("{artist}, {}", ago(date, now() / 86_400).unwrap_or_else(|| date.year.to_string()))
            }
            None => artist,
        };
        Some(Self {
            name: album.name.to_string(),
            about,
            images: album.images.clone(),
            source: Source::Item(album.uri?),
            look: Look::Plain,
        })
    }

    pub fn artist(artist: &Artist) -> Self {
        let source = Source::Item(artist.uri);
        Self {
            name: artist.name.to_string(),
            about: "Artist".into(),
            images: artist.images.clone(),
            source,
            look: Look::Round,
        }
    }
}

/// A cover with its name. Lifts and glows in the color of the cover under the pointer.
pub fn card(app: &App, ui: &mut Ui, place: Rect, card: &Card, index: usize, out: &mut Actions) {
    // Those just out of sight too, so that the keyboard can go on.
    if !ui.is_rect_visible(place.expand2(vec2(0.0, SHELF))) {
        return;
    }
    let come = arrive(ui, app.view_at, 0.05 + 0.035 * index.min(14) as f32, app.reduced);
    let ui = &mut layer(ui, ("card", &card.source, index), come);
    let response = press(ui, place, "open", &card.name, 14.0);
    let over = ui.rect_contains_pointer(place);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), over);
    let down = if response.is_pointer_button_down_on() { 2.0 } else { 0.0 };
    let place = place.translate(vec2(0.0, 26.0 * (1.0 - come) - 5.0 * lit + down));
    let art = Rect::from_min_size(place.min + vec2(12.0, 12.0), Vec2::splat(CARD));
    if lit > 0.01 {
        let url = picture(&card.images, CARD * ui.ctx().pixels_per_point());
        let color = match url.and_then(|url| app.covers.get(&url)) {
            Some(CoverState::Ready(_, color, _)) => t::mix(*color, t::TEXT, 0.15),
            _ => t::COPPER,
        };
        anim::glow(ui.painter(), art.center() + vec2(0.0, 14.0), CARD * 0.92, color.gamma_multiply(0.42 * lit));
        ui.painter().rect_filled(place, 14.0, Color32::WHITE.gamma_multiply(0.045 * lit));
        anim::light(ui, place, 14.0, 0.09 * lit);
    }
    behind(app, ui, art, card, response.id, lit);
    match card.look {
        Look::Round => shaped_cover(app, ui, art, CARD / 2.0, &card.images, out),
        _ => cover(app, ui, art, &card.images, out),
    }
    let width = CARD - 44.0 * lit;
    let at = art.left_bottom();
    line(ui.painter(), at + vec2(0.0, 18.0), Align2::LEFT_CENTER, &card.name, bold(14.5), t::TEXT, width);
    line(ui.painter(), at + vec2(0.0, 38.0), Align2::LEFT_CENTER, &card.about, regular(12.5), t::MUTED, width);
    // Beside the cover, never on it: artwork stays whole.
    if lit > 0.05 {
        let center = art.right_bottom() + vec2(-18.0, 28.0 + 14.0 * (1.0 - lit));
        if play_button(ui, center, &card.name, lit) {
            return out.push(Action::PlayAll(card.source.clone()));
        }
    }
    right_click(ui, &response, place, |ui| card_menu(app, ui, card, out));
    if response.clicked() {
        let radius = if card.look == Look::Round { CARD / 2.0 } else { 8.0 };
        flight::depart(ui, &card.source, &card.name, &card.images, art, radius);
        open(ui, &card.source, out);
    }
}

/// What looks out from behind a cover. It comes out further under the pointer.
fn behind(app: &App, ui: &Ui, art: Rect, card: &Card, id: Id, lit: f32) {
    let url = picture(&card.images, CARD * ui.ctx().pixels_per_point());
    let color = match url.and_then(|url| app.covers.get(&url)) {
        Some(CoverState::Ready(_, color, _)) => *color,
        _ => t::ACTIVE,
    };
    let p = ui.painter();
    match card.look {
        Look::Plain | Look::Round => {}
        Look::Stack => {
            for (i, amount) in [(2.0, 0.62), (1.0, 0.36)] {
                let up = i * (4.0 + 1.5 * lit);
                let back =
                    Rect::from_min_max(art.min + vec2(8.0 * i, -up), pos2(art.right() - 8.0 * i, art.center().y));
                p.rect_filled(back, 7.0, t::mix(t::mix(color, t::TEXT, 0.12), t::WINDOW, amount));
            }
        }
        Look::Record => {
            let radius = art.height() * 0.46;
            let center = pos2(art.right() - radius + 15.0 + 7.0 * lit, art.center().y);
            p.circle(center, radius, t::ACTIVE, Stroke::new(1.2, t::mix(t::ACTIVE, t::TEXT, 0.22)));
            for i in 1..5 {
                let line = Stroke::new(1.0, Color32::from_black_alpha(70));
                p.circle_stroke(center, radius - 3.5 * i as f32, line);
            }
            // A light that wanders around the edge while the record turns.
            let step = if app.reduced { 0.0 } else { ui.input(|input| input.stable_dt).min(0.1) * 2.2 * lit };
            let turn = ui.data_mut(|data| {
                let turn = data.get_temp_mut_or_insert_with(id.with("turn"), || 0.0_f32);
                *turn += step;
                *turn
            });
            if lit > 0.01 && !app.reduced {
                ui.ctx().request_repaint();
            }
            let shine = |i: usize| {
                let angle = -0.30 + 0.05 * i as f32 + 0.5 * turn.sin();
                center + (radius - 7.0) * Vec2::angled(angle)
            };
            let points = (0..12).map(shine).collect();
            p.add(egui::Shape::line(points, Stroke::new(9.0, t::mix(color, t::TEXT, 0.4).gamma_multiply(0.45))));
        }
    }
}

const SECOND_CLICK: f64 = 0.45;

/// How far the hand may move between the two clicks of a double click.
const SHAKE: f32 = 12.0;

/// What a second click plays, and when and where the first one was.
type Opened = (Option<Source>, f64, Pos2);

/// Opens a page from its card.
fn open(ui: &Ui, source: &Source, out: &mut Actions) {
    opened(ui, Some(source.clone()));
    out.push(Action::Open(View::Page(source.clone())));
}

/// Remembers that a click has opened a page. Whatever was clicked is gone by the time of a
/// second click, so [`second_click`] has to wait for that one.
pub fn opened(ui: &Ui, songs: Option<Source>) {
    let click = ui.input(|input| {
        // Nobody presses a key twice by habit.
        let at = input.pointer.interact_pos().filter(|_| input.pointer.primary_clicked());
        at.map(|at| (input.time, at))
    });
    if let Some((time, at)) = click {
        ui.data_mut(|data| data.insert_temp::<Opened>(Id::unique("opened"), (songs, time, at)));
    }
}

/// The same for everything else that leads to a page, unless a card has said more already.
pub fn page_opened(ui: &Ui) {
    let now = ui.input(|input| input.time);
    let known = ui.data(|data| data.get_temp::<Opened>(Id::unique("opened")));
    if known.is_none_or(|(_, time, _)| time != now) {
        opened(ui, None);
    }
}

/// Plays a page if its card was clicked twice. For that moment, nothing that comes to lie
/// below the mouse on the new page can be pressed by accident. Everything else can.
pub fn second_click(ui: &Ui, rect: Rect, out: &mut Actions) {
    let id = Id::unique("opened");
    let now = ui.input(|input| input.time);
    let Some((songs, time, at)) = ui.data(|data| data.get_temp::<Opened>(id)) else { return };
    if now - time > SECOND_CLICK {
        return ui.data_mut(|data| data.remove::<Opened>(id));
    }
    let place = Rect::from_center_size(at, Vec2::splat(2.0 * SHAKE)).intersect(rect);
    if place.is_positive() && ui.interact(place, id, Sense::CLICK).clicked() {
        // It stays, because some click three times.
        ui.data_mut(|data| data.insert_temp::<Opened>(id, (None, time, at)));
        out.extend(songs.map(Action::PlayAll));
    }
}

/// The albums the listener has saved.
pub fn albums(app: &App, ui: &mut Ui, rect: Rect, out: &mut Actions) {
    let area = egui::ScrollArea::vertical().id_salt("albums").auto_shrink(false).scroll_source(scrolling(app));
    area.show_viewport(ui, |ui, _| {
        let origin = ui.max_rect().min;
        let at = origin + vec2(24.0, 44.0);
        line(ui.painter(), at, Align2::LEFT_CENTER, "Albums", bold(34.0), t::TEXT, 300.0);
        let empty = Vec::new();
        let (albums, about) = match &app.albums {
            None => (&empty, "Loading your albums ...".to_owned()),
            Some(Err(reason)) => (&empty, reason.to_string()),
            Some(Ok(albums)) if albums.is_empty() => {
                (albums, "Press the heart on an album, and it will wait for you here.".to_owned())
            }
            Some(Ok(albums)) => (albums, format!("{} saved, newest first", albums.len())),
        };
        let below = at + vec2(0.0, 34.0);
        line(ui.painter(), below, Align2::LEFT_CENTER, &about, regular(14.5), t::SECOND, rect.width() - 48.0);
        let again = Rect::from_min_size(below + vec2(0.0, 26.0), vec2(116.0, 38.0));
        if matches!(app.albums, Some(Err(_))) && text_button(ui, again, "Try again", true, 1.0) {
            out.push(Action::RetryAlbums);
        }
        let columns = (((rect.width() - 24.0) / STEP) as usize).max(1);
        let wide = (rect.width() - 24.0) / columns as f32;
        let top = 100.0;
        for (i, one) in albums.iter().filter_map(|album| Card::album(album)).enumerate() {
            let at = vec2(12.0 + (i % columns) as f32 * wide, top + (i / columns) as f32 * (TALL + 6.0));
            card(app, ui, Rect::from_min_size(origin + at, vec2(CARD + 24.0, TALL)), &one, i, out);
        }
        ui.set_height(top + albums.len().div_ceil(columns) as f32 * (TALL + 6.0) + 16.0);
    });
}

fn play_button(ui: &Ui, center: egui::Pos2, name: &str, shown: f32) -> bool {
    let rect = Rect::from_center_size(center, Vec2::splat(36.0));
    let response: Response = press(ui, rect, "play", &format!("Play {name}"), 11.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    let rect = rect.expand(2.5 * lit - 5.0 * (1.0 - shown));
    ui.painter().rect_filled(rect, 11.0, t::mix(t::COPPER, t::APRICOT, lit).gamma_multiply(shown));
    t::icon(ui.painter(), Icon::Play, rect.center(), 14.0, t::ON_COPPER.gamma_multiply(shown));
    response.clicked()
}

/// A row of cards that is turned page by page. Returns its height.
pub fn shelf(app: &App, ui: &mut Ui, place: Rect, title: &str, about: &str, cards: &[Card], out: &mut Actions) -> f32 {
    if cards.is_empty() {
        return 0.0;
    }
    let place = Rect::from_min_size(place.min, vec2(place.width(), SHELF));
    let fits = ((place.width() / STEP) as usize).max(1);
    // Every page begins with its first card, also if another one has a shelf of the same name.
    let id = Id::unique(("shelf", app.view(), title));
    let mut first = ui.data(|data| data.get_temp::<usize>(id)).unwrap_or(0).min(cards.len().saturating_sub(fits));
    if ui.is_rect_visible(place) {
        let at = place.min + vec2(12.0, 22.0);
        let width = place.width() - 110.0;
        let name = line(ui.painter(), at, Align2::LEFT_CENTER, title, bold(21.0), t::TEXT, width);
        let beside = pos2(name.right() + 14.0, at.y + 2.0);
        line(ui.painter(), beside, Align2::LEFT_CENTER, about, regular(13.0), t::MUTED, width - name.width() - 14.0);
        for (dx, icon, label, possible, to) in [
            (62.0, Icon::Back, "Earlier", first > 0, first.saturating_sub(fits)),
            (
                26.0,
                Icon::Forward,
                "More",
                first + fits < cards.len(),
                (first + fits).min(cards.len().saturating_sub(fits)),
            ),
        ] {
            let center = pos2(place.right() - dx, at.y);
            if !possible {
                t::icon(ui.painter(), icon, center, 13.0, t::ACTIVE);
            } else if crate::ui::icon_button(ui, center, 13.0, icon, &format!("{label}: {title}"), false) {
                first = to;
            }
        }
    }
    ui.data_mut(|data| data.insert_temp(id, first));
    let time = if app.reduced { 0.0 } else { 0.35 };
    let shift = ui.ctx().animate_value_with_time(id.with("shift"), first as f32 * STEP, time);
    let row = Rect::from_min_max(place.min + vec2(0.0, 44.0), place.max);
    let inner = &mut layer(ui, ("row", title), 1.0);
    inner.set_clip_rect(row.expand2(vec2(4.0, 14.0)).intersect(ui.clip_rect()));
    for (i, one) in cards.iter().enumerate() {
        let x = row.left() + i as f32 * STEP - shift;
        if x > row.right() || x + STEP < row.left() {
            continue;
        }
        card(app, inner, Rect::from_min_size(pos2(x, row.top()), vec2(CARD + 24.0, TALL)), one, i, out);
    }
    SHELF
}

fn radios(app: &App) -> Vec<Card> {
    let radio = |track: &rustle_core::Track| Card {
        name: format!("{} radio", track.name),
        about: format!("Like {}", track.artist_line()),
        images: track.album.images.clone(),
        source: Source::Radio(track.uri),
        look: Look::Record,
    };
    app.discoveries.seeds.iter().map(radio).collect()
}

fn mixes(app: &App) -> Vec<Card> {
    let mix = |(title, about): &(String, String)| {
        let source = Source::Mix(title.clone());
        let images = app.pages.get(&source).map(|page| page.head.images.clone()).unwrap_or_default();
        Card { name: title.clone(), about: about.clone(), images, source, look: Look::Stack }
    };
    app.discoveries.mixes.iter().map(mix).collect()
}

fn releases(app: &App) -> Vec<Card> {
    app.discoveries.releases.iter().filter_map(|album| Card::album(album)).collect()
}

pub fn home(app: &App, ui: &mut Ui, rect: Rect, out: &mut Actions) {
    let area = egui::ScrollArea::vertical().id_salt("home").auto_shrink(false).scroll_source(scrolling(app));
    area.show_viewport(ui, |ui, _| {
        let origin = ui.max_rect().min;
        let wide = rect.width() - 32.0;
        let hero = Rect::from_min_size(origin + vec2(16.0, 16.0), vec2(wide, 196.0));
        banner(app, ui, hero, out);
        let mut y = hero.bottom() + 14.0;
        y += tiles(app, ui, Rect::from_min_size(pos2(hero.left(), y), vec2(wide, 0.0)), out) + 8.0;
        y += lately(app, ui, Rect::from_min_size(pos2(hero.left(), y), vec2(wide, 0.0)), out);
        let playlist = |playlist: &rustle_core::Playlist| Card {
            name: playlist.name.to_string(),
            about: format!("{} songs", playlist.total),
            images: playlist.images.clone(),
            source: Source::Item(playlist.uri),
            look: Look::Plain,
        };
        let playlists: Vec<Card> = app.playlists.iter().map(playlist).collect();
        for (title, about, cards) in [
            ("Made from your library", "Mixed on this PC", mixes(app)),
            ("Find something new", "Radios that start from songs you like", radios(app)),
            ("New from your artists", "Latest albums and singles", releases(app)),
            ("Your playlists", "", playlists),
        ] {
            y += shelf(
                app,
                ui,
                Rect::from_min_size(pos2(hero.left() - 4.0, y), vec2(wide + 4.0, 0.0)),
                title,
                about,
                &cards,
                out,
            );
        }
        ui.set_height(y - origin.y + 16.0);
    });
}

fn banner(app: &App, ui: &mut Ui, place: Rect, out: &mut Actions) {
    if !ui.is_rect_visible(place) {
        return;
    }
    let come = arrive(ui, app.view_at, 0.0, app.reduced);
    let ui = &mut layer(ui, "banner", come);
    ui.set_clip_rect(place.expand(1.0).intersect(ui.clip_rect()));
    let time = if app.reduced { 0.0 } else { anim::clock(ui, Id::unique("sky"), 1.0) };
    let hour = (app.hour)();
    sky::draw(ui.painter(), place, hour, time);
    let p = ui.painter();
    let hello = match hour {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        _ => "Good evening",
    };
    let x = place.left() + 28.0 - 20.0 * (1.0 - come);
    // As far as the sun or the moon.
    let width = place.width() - 232.0;
    line(p, pos2(x, place.top() + 52.0), Align2::LEFT_CENTER, hello, bold(36.0), t::TEXT, width);
    let about = match hour {
        5..=11 => "Something good to start the day?",
        12..=17 => "Let the DJ pick, or go and find something new.",
        18..=22 => "Time to wind down, or to turn it up.",
        _ => "Still up? The DJ is too.",
    };
    line(p, pos2(x, place.top() + 88.0), Align2::LEFT_CENTER, about, regular(15.0), t::TEXT, width);
    let button = |i: f32| Rect::from_min_size(pos2(x + i * 158.0, place.bottom() - 66.0), vec2(146.0, 42.0));
    if text_button(ui, button(0.0), "Start the DJ", true, 1.0) {
        out.push(Action::Dj);
    }
    if text_button(ui, button(1.0), "Discover", false, 1.0) {
        out.push(Action::Open(View::Discover));
    }
}

/// The lists played last, one click away. Returns the height.
fn tiles(app: &App, ui: &mut Ui, place: Rect, out: &mut Actions) -> f32 {
    let columns = if place.width() > 620.0 { 3 } else { 2 };
    let wide = (place.width() + 10.0) / columns as f32;
    let liked = ("Liked songs".to_owned(), Arc::default(), Source::Liked);
    // Those played last come first, the others keep their order.
    let mut lists: Vec<&rustle_core::Playlist> = app.playlists.iter().collect();
    lists.sort_by_key(|list| app.recent.lists.iter().position(|uri| *uri == list.uri).unwrap_or(usize::MAX));
    let lists = lists.into_iter().map(|list| (list.name.to_string(), list.images.clone(), Source::Item(list.uri)));
    let all: Vec<(String, Arc<[Image]>, Source)> = std::iter::once(liked).chain(lists).take(6).collect();
    for (i, (name, images, source)) in all.iter().enumerate() {
        let at = place.min + vec2((i % columns) as f32 * wide, (i / columns) as f32 * 66.0);
        let tile = Rect::from_min_size(at, vec2(wide - 10.0, 56.0));
        if !ui.is_rect_visible(tile) {
            continue;
        }
        let come = arrive(ui, app.view_at, 0.06 + 0.04 * i as f32, app.reduced);
        let ui = &mut layer(ui, ("tile", i), come);
        let response = press(ui, tile, "tile", &format!("Open {name}"), 12.0);
        let over = ui.rect_contains_pointer(tile);
        let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), over);
        let tile = tile.translate(vec2(0.0, 18.0 * (1.0 - come) - 2.0 * lit));
        ui.painter().rect_filled(tile, 12.0, Color32::WHITE.gamma_multiply(0.05 + 0.04 * lit));
        anim::light(ui, tile, 12.0, 0.10 * lit);
        let art = Rect::from_min_size(tile.min + vec2(8.0, 8.0), Vec2::splat(40.0));
        if *source == Source::Liked {
            ui.painter().rect_filled(art, 4.0, t::mix(t::RUST, t::COPPER, 0.35));
            t::icon(ui.painter(), Icon::Heart, art.center(), 19.0, t::TEXT);
        } else {
            cover(app, ui, art, images, out);
        }
        let at = art.right_center() + vec2(12.0 + 3.0 * lit, 0.0);
        line(ui.painter(), at, Align2::LEFT_CENTER, name, bold(14.0), t::TEXT, tile.right() - at.x - 12.0 - 40.0 * lit);
        let (name_of, look) = (name.clone(), Look::Plain);
        let page = Card { name: name_of, about: String::new(), images: images.clone(), source: source.clone(), look };
        right_click(ui, &response, tile, |ui| card_menu(app, ui, &page, out));
        if lit > 0.05 && play_button(ui, tile.right_center() - vec2(26.0, 0.0), name, lit) {
            out.push(Action::PlayAll(source.clone()));
        } else if response.clicked() {
            flight::depart(ui, source, name, images, art, 4.0);
            open(ui, source, out);
        }
    }
    let waiting = if app.is_filling() { all.len()..6 } else { 0..0 };
    for i in waiting.clone() {
        let at = place.min + vec2((i % columns) as f32 * wide, (i / columns) as f32 * 66.0);
        let time = ui.input(|input| input.time);
        anim::waiting(ui.painter(), Rect::from_min_size(at, vec2(wide - 10.0, 56.0)), 12.0, time);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
    all.len().max(waiting.end).div_ceil(columns) as f32 * 66.0
}

pub fn discover(app: &App, ui: &mut Ui, rect: Rect, time: f64, out: &mut Actions) {
    let area = egui::ScrollArea::vertical().id_salt("discover").auto_shrink(false).scroll_source(scrolling(app));
    area.show_viewport(ui, |ui, _| {
        let origin = ui.max_rect().min;
        let (left, wide) = (origin.x + 12.0, rect.width() - 28.0);
        let mut y = origin.y + 16.0;
        let (fresh, radios, mixes) = (releases(app), radios(app), mixes(app));
        let shown = showcase(&fresh, &radios, &mixes);
        if !shown.is_empty() {
            spotlight(app, ui, Rect::from_min_size(pos2(left + 4.0, y), vec2(wide - 4.0, STAGE)), &shown, time, out);
            y += STAGE + 14.0;
        }
        y += heading(ui, pos2(left + 12.0, y), "Pick a mood", "", wide);
        y += moods::tiles(app, ui, Rect::from_min_size(pos2(left + 4.0, y), vec2(wide - 4.0, 0.0)), out) + 8.0;
        y += picks(app, ui, Rect::from_min_size(pos2(left + 4.0, y), vec2(wide - 4.0, 0.0)), out);
        let similar: Vec<Card> = app.discoveries.similar.iter().map(Card::artist).collect();
        let shelves = [
            ("Radios for you", "Each one starts from a song you like", radios),
            ("Fresh releases", "From artists in your library", fresh),
            ("Artists you might like", "Similar to the ones you play", similar),
            ("Hidden in your library", "Mixes of songs you already like", mixes),
        ];
        let empty = shelves.iter().all(|(_, _, cards)| cards.is_empty());
        for (title, about, cards) in &shelves {
            y += shelf(app, ui, Rect::from_min_size(pos2(left, y), vec2(wide, 0.0)), title, about, cards, out);
        }
        if empty {
            let liked = app.pages.get(&Source::Liked);
            let text = match liked {
                Some(page) if page.complete => "Like a few songs, and suggestions will appear here.",
                Some(page) if page.failed.is_some() => {
                    "Your liked songs could not be loaded, so there are no suggestions yet."
                }
                _ => "Looking through your liked songs ...",
            };
            line(ui.painter(), pos2(left + 12.0, y + 24.0), Align2::LEFT_CENTER, text, regular(15.0), t::SECOND, wide);
            y += 60.0;
        }
        ui.set_height(y - origin.y + 16.0);
    });
}

/// Returns its height.
fn heading(ui: &Ui, at: egui::Pos2, title: &str, about: &str, width: f32) -> f32 {
    let at = at + vec2(0.0, 18.0);
    let name = line(ui.painter(), at, Align2::LEFT_CENTER, title, bold(21.0), t::TEXT, width);
    let beside = pos2(name.right() + 14.0, at.y + 2.0);
    line(ui.painter(), beside, Align2::LEFT_CENTER, about, regular(13.0), t::MUTED, width - name.width() - 40.0);
    44.0
}

/// Songs to play right away, without opening a page first.
fn picks(app: &App, ui: &mut Ui, place: Rect, out: &mut Actions) -> f32 {
    songs(app, ui, place, PICKS, "Pick", 3, out)
}

const ROW: f32 = 54.0;

/// The first songs of a page made by the app, in columns. Returns the height.
fn songs(app: &App, ui: &mut Ui, place: Rect, title: &str, label: &'static str, rows: usize, out: &mut Actions) -> f32 {
    let source = Source::Mix(title.into());
    let Some(page) = app.pages.get(&source).filter(|page| !page.tracks.is_empty()) else { return 0.0 };
    let columns = ((place.width() / 290.0) as usize).clamp(1, 4);
    let top = heading(ui, place.min + vec2(8.0, 0.0), title, &page.head.subtitle, place.width());
    let wide = (place.width() + 10.0) / columns as f32;
    let count = page.tracks.len().min(columns * rows);
    for (i, track) in page.tracks.iter().take(count).enumerate() {
        let at = place.min + vec2((i % columns) as f32 * wide, top + (i / columns) as f32 * (ROW + 8.0));
        let row = Rect::from_min_size(at, vec2(wide - 10.0, ROW));
        if !ui.is_rect_visible(row) {
            continue;
        }
        let come = arrive(ui, app.view_at, 0.12 + 0.03 * i as f32, app.reduced);
        let ui = &mut layer(ui, (label, i), come);
        ui.painter().rect_filled(row, 11.0, Color32::from_white_alpha(9));
        let play = Action::PlayPage(source.clone(), Some(i));
        let song = SongLine { label, play, added: None, from: Some((source.clone(), i)), note: None };
        song_line(app, ui, row.shrink2(vec2(4.0, 0.0)), track, song, out);
    }
    top + count.div_ceil(columns) as f32 * (ROW + 8.0) + 10.0
}

/// What was played last, with the week beside it if there is room. Returns the height.
fn lately(app: &App, ui: &mut Ui, place: Rect, out: &mut Actions) -> f32 {
    const WEEK: f32 = 300.0;
    let has_week = app.week.days.iter().sum::<usize>() > 0;
    let beside = has_week && place.width() > 860.0;
    let list = Rect::from_min_size(place.min, vec2(place.width() - if beside { WEEK + 16.0 } else { 0.0 }, 0.0));
    let tall = songs(app, ui, list, RECENTLY, "Played", 3, out);
    if !has_week {
        return tall;
    }
    let size = vec2(if beside { WEEK } else { place.width() }, 3.0 * (ROW + 8.0) - 8.0);
    let corner = if beside { pos2(place.right() - WEEK, place.top()) } else { place.min + vec2(0.0, tall) };
    heading(ui, corner + vec2(8.0, 0.0), "Your week", "Played in Rustle", size.x);
    statistics::invitation(ui, corner + vec2(size.x - 20.0, 19.0), out);
    week(app, ui, Rect::from_min_size(corner + vec2(0.0, 44.0), size));
    let own = 44.0 + size.y + 18.0;
    if beside { tall.max(own) } else { tall + own }
}

/// How many songs were heard on each of the last seven days, and whose.
fn week(app: &App, ui: &mut Ui, place: Rect) {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    if !ui.is_rect_visible(place) {
        return;
    }
    let come = arrive(ui, app.view_at, 0.2, app.reduced);
    let ui = &mut layer(ui, "week", come);
    ui.painter().rect_filled(place, 13.0, Color32::from_white_alpha(9));
    let all: usize = app.week.days.iter().sum();
    let at = place.min + vec2(16.0, 24.0);
    let motion = Motion { since: app.view_at.elapsed().as_secs_f32() - 0.2, reduced: app.reduced };
    let counted = motion.counted(ui, "week", all as f64).round().to_string();
    let count = line(ui.painter(), at, Align2::LEFT_CENTER, &counted, heavy(26.0), t::TEXT, 120.0);
    let songs = if all == 1 { "song" } else { "songs" };
    let beside = pos2(count.right() + 7.0, at.y + 4.0);
    line(ui.painter(), beside, Align2::LEFT_CENTER, songs, regular(13.5), t::SECOND, 60.0);
    if let Some(artist) = &app.week.artist {
        let text = format!("Mostly {artist}");
        let room = place.right() - beside.x - 72.0;
        let at = pos2(place.right() - 16.0, at.y + 4.0);
        line(ui.painter(), at, Align2::RIGHT_CENTER, &text, regular(13.0), t::SECOND, room);
    }
    let most = app.week.days.iter().copied().max().unwrap_or(1).max(1) as f32;
    let today = rustle_win::today(now()).1;
    let (top, floor) = (place.top() + 66.0, place.bottom() - 30.0);
    let step = (place.width() - 24.0) / 7.0;
    for (i, &songs) in app.week.days.iter().enumerate() {
        let x = place.left() + 12.0 + step * (i as f32 + 0.5);
        let grown = arrive(ui, app.view_at, 0.25 + 0.05 * i as f32, app.reduced);
        let tall = (floor - top) * songs as f32 / most * grown;
        let color = if i == 6 { t::COPPER } else { t::mix(t::RUST, t::WINDOW, 0.25) };
        let color = if songs == 0 { Color32::from_white_alpha(20) } else { color };
        let bar = Rect::from_min_max(pos2(x - 9.0, floor - tall.max(3.0)), pos2(x + 9.0, floor));
        ui.painter().rect_filled(bar, 4.0_f32.min(bar.height() / 2.0), color);
        if songs > 0 {
            let at = pos2(x, bar.top() - 8.0);
            line(ui.painter(), at, Align2::CENTER_CENTER, &songs.to_string(), regular(11.0), t::SECOND, step);
        }
        let name = DAYS[(today + 1 + i) % 7];
        let color = if i == 6 { t::TEXT } else { t::MUTED };
        line(ui.painter(), pos2(x, floor + 15.0), Align2::CENTER_CENTER, name, regular(11.5), color, step);
    }
}

const STAGE: f32 = 232.0;
/// Seconds until the next one takes the stage.
const TURN: f64 = 12.0;

/// A few things for the stage, of different kinds. Each has a word about what it is.
fn showcase<'a>(fresh: &'a [Card], radios: &'a [Card], mixes: &'a [Card]) -> Vec<(&'static str, &'a Card)> {
    let one = |kind: &'static str, card: Option<&'a Card>| card.map(|card| (kind, card));
    [
        one("NEW RELEASE", fresh.first()),
        one("RADIO FOR YOU", radios.first()),
        one("FROM YOUR LIBRARY", mixes.get(1).or(mixes.first())),
        one("NEW RELEASE", fresh.get(1)),
        one("RADIO FOR YOU", radios.get(1)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// One thing at a time in large, in the colors of its cover. The small covers choose another
/// one. It moves on by itself, but never while the pointer is on it.
fn spotlight(app: &App, ui: &mut Ui, place: Rect, all: &[(&str, &Card)], time: f64, out: &mut Actions) {
    if !ui.is_rect_visible(place) {
        return;
    }
    let come = arrive(ui, app.view_at, 0.0, app.reduced);
    let ui = &mut layer(ui, "spotlight", come);
    let id = Id::unique("spotlight");
    let (mut now, mut since) = ui.data(|data| data.get_temp::<(usize, f64)>(id)).unwrap_or((0, time));
    let waits = app.reduced || app.dj.swoosh.is_open() || ui.rect_contains_pointer(place);
    if waits {
        // Starts counting again from the moment it is left alone.
        since = since.max(time - TURN + 4.0);
    } else if time - since > TURN {
        (now, since) = (now + 1, time);
    }
    now %= all.len();
    // A column at the right, if there is room for it.
    let small = if place.width() > 620.0 && all.len() > 1 { 32.0 } else { 0.0 };
    let choice = |i: usize| {
        let y = place.center().y + (i as f32 - (all.len() - 1) as f32 / 2.0) * (small + 9.0);
        Rect::from_center_size(pos2(place.right() - 24.0 - small / 2.0, y), Vec2::splat(small))
    };
    for (i, (_, card)) in all.iter().enumerate().filter(|_| small > 0.0) {
        let button = choice(i);
        if press(ui, button, ("choose", i), &format!("Show {}", card.name), 5.0).clicked() && i != now {
            (now, since) = (i, time);
        }
    }
    ui.data_mut(|data| data.insert_temp(id, (now, since)));

    let (kind, card) = all[now];
    let wanted = card.images.iter().find_map(|image| app.washes.get(&image.url)).unwrap_or(&anim::PLAIN);
    let colors = anim::blend(ui, id.with("colors"), wanted, app.reduced);
    let flowing = if app.reduced { 0.0 } else { anim::clock(ui, id.with("flow"), 1.0) };
    anim::flow(ui.painter(), place, 16.0, &colors, flowing);
    // What was chosen glides in. The time since then is kept apart from the countdown.
    let (shown, at) = ui.data(|data| data.get_temp::<(usize, f64)>(id.with("shown"))).unwrap_or((now, -9.0));
    let at = if shown == now { at } else { time };
    ui.data_mut(|data| data.insert_temp(id.with("shown"), (now, at)));
    let part = if app.reduced { 1.0 } else { anim::ease_out((time - at) as f32 / 0.55) };
    if part < 1.0 {
        ui.ctx().request_repaint();
    }

    let size = STAGE - 56.0;
    let art = Rect::from_min_size(place.min + vec2(28.0, 28.0 + 26.0 * (1.0 - part)), Vec2::splat(size));
    {
        let ui = &mut layer(ui, ("shown", now), part);
        anim::glow(ui.painter(), art.center() + vec2(0.0, 16.0), size * 0.86, Color32::from_black_alpha(110));
        behind(app, ui, art, card, id.with(now), 0.6);
        match card.look {
            Look::Round => shaped_cover(app, ui, art, size / 2.0, &card.images, out),
            _ => cover(app, ui, art, &card.images, out),
        }
        let x = art.right() + 44.0 + 30.0 * (1.0 - part);
        let width = place.right() - x - small - 40.0;
        let soft = Color32::from_white_alpha(190);
        line(ui.painter(), pos2(x, art.top() + 14.0), Align2::LEFT_CENTER, kind, bold(12.0), soft, width);
        let font = heavy(if card.name.chars().count() > 22 { 27.0 } else { 36.0 });
        line(ui.painter(), pos2(x, art.top() + 50.0), Align2::LEFT_CENTER, &card.name, font, Color32::WHITE, width);
        line(ui.painter(), pos2(x, art.top() + 86.0), Align2::LEFT_CENTER, &card.about, regular(15.0), soft, width);
        let button = |i: f32| Rect::from_min_size(pos2(x + 112.0 * i, art.bottom() - 46.0), vec2(102.0, 42.0));
        if glass(ui, button(0.0), "Play", None, true, 1.0) {
            out.push(Action::PlayAll(card.source.clone()));
        }
        if glass(ui, button(1.0), "Open", None, false, 1.0) {
            out.push(Action::Open(View::Page(card.source.clone())));
        }
    }
    for (i, (_, card)) in all.iter().enumerate().filter(|_| small > 0.0) {
        let button = choice(i);
        let on = ui.ctx().animate_bool_responsive(id.with(("on", i)), i == now || ui.rect_contains_pointer(button));
        let ui = &mut layer(ui, ("small", i), 0.55 + 0.45 * on);
        cover(app, ui, button, &card.images, out);
        if i == now {
            ui.painter().rect_stroke(button.expand(2.5), 6.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Middle);
        }
    }
}
