//! The statistics page: what was heard in Rustle, what Spotify counted on all devices, and
//! what is in the library.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, Id, Pos2, Rect, Ui, Vec2, pos2, vec2};
use rustle_core::{Artist, Length};
use rustle_spotify::{Favourites, Source, Span};

use crate::anim::{self, ease_out};
use crate::app::{Action, App, MOST_PLAYED, View, top_songs};
use crate::browse::{Card, Look};
use crate::charts::{self, BAR, Entry, Motion};
use crate::settings::choice;
use crate::stats::{Listening, Period, month_of, spoken};
use crate::theme::{self as t, Icon, bold, heavy, line, regular};
use crate::ui::{
    Actions, SongLine, card_menu, grouped, layer, press, right_click, scrolling, shaped_cover, song_line, text_button,
};

const GAP: f32 = 12.0;
const PAD: f32 = 20.0;
const TILE: f32 = 98.0;
const ROW: f32 = 54.0;
/// From here on, two cards stand side by side.
const BROAD: f32 = 860.0;
const PERIODS: [Period; 3] = [Period::Week, Period::Month, Period::All];
const SPANS: [Span; 3] = [Span::Weeks, Span::Months, Span::Years];

pub fn page(app: &App, ui: &mut Ui, rect: Rect, out: &mut Actions) {
    let area = egui::ScrollArea::vertical().id_salt("statistics").auto_shrink(false).scroll_source(scrolling(app));
    area.show_viewport(ui, |ui, _| {
        let origin = ui.max_rect().min;
        let wide = (rect.width() - 48.0).min(1240.0);
        let place = |y: f32| Rect::from_min_size(pos2(origin.x + 24.0, y), vec2(wide, 0.0));
        line(ui.painter(), origin + vec2(24.0, 44.0), Align2::LEFT_CENTER, "Statistics", bold(34.0), t::TEXT, wide);
        let y = here(app, ui, place(origin.y + 88.0), out);
        let y = there(app, ui, place(y + 34.0), out);
        let y = library(app, ui, place(y + 34.0), out);
        ui.set_height(y - origin.y + 30.0);
    });
}

/// How long a part of this page has been seen, since the page was opened.
fn seen(app: &App, ui: &Ui, name: &str) -> f32 {
    let id = Id::unique(("seen", name));
    let kept = ui.data(|data| data.get_temp::<(Instant, Instant)>(id));
    let (_, at) = kept.filter(|(visit, _)| *visit == app.view_at).unwrap_or((app.view_at, Instant::now()));
    ui.data_mut(|data| data.insert_temp(id, (app.view_at, at)));
    at.elapsed().as_secs_f32()
}

/// A part of the page with a ground of its own, which rises when it is seen first.
fn card(app: &App, ui: &mut Ui, rect: Rect, name: &str, content: impl FnOnce(&mut Ui, Rect, Motion)) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let motion = Motion { since: seen(app, ui, name), reduced: app.reduced };
    let come = if app.reduced { 1.0 } else { ease_out(motion.since / 0.42) };
    if come < 1.0 {
        ui.ctx().request_repaint();
    }
    let rect = rect.translate(vec2(0.0, 22.0 * (1.0 - come)));
    let ui = &mut layer(ui, name, come);
    ui.painter().rect_filled(rect, 14.0, Color32::WHITE.gamma_multiply(0.045));
    let near = ui.ctx().animate_bool_responsive(ui.scope_id().with("near"), ui.rect_contains_pointer(rect));
    anim::light(ui, rect, 14.0, 0.035 * near);
    content(ui, rect.shrink2(vec2(PAD, 0.0)), motion);
}

/// The title of a card, with a few words about what stands out.
fn titled(ui: &Ui, inside: Rect, title: &str, about: &str) {
    let at = inside.min + vec2(0.0, 27.0);
    line(ui.painter(), at, Align2::LEFT_CENTER, title, bold(15.5), t::TEXT, inside.width());
    line(ui.painter(), at + vec2(0.0, 20.0), Align2::LEFT_CENTER, about, regular(12.5), t::SECOND, inside.width());
}

/// The title of a third of the page. Returns where it ends, and the place for a switch.
fn head(ui: &Ui, place: Rect, title: &str, about: &str) -> (f32, Rect) {
    const SWITCH: f32 = 276.0;
    let at = place.min + vec2(0.0, 14.0);
    line(ui.painter(), at, Align2::LEFT_CENTER, title, bold(22.0), t::TEXT, place.width());
    let room = place.width() - SWITCH - 20.0;
    let below = at + vec2(0.0, 16.0);
    let about = t::lines(ui.painter(), below, Align2::LEFT_TOP, about, regular(13.0), t::SECOND, room);
    let switch = Rect::from_min_size(pos2(place.right() - SWITCH, place.top() + 6.0), vec2(SWITCH, 36.0));
    // The reason for a failure can be longer than one line.
    ((place.top() + 62.0).max(about.bottom() + 12.0), switch)
}

struct Tile<'a> {
    name: &'a str,
    value: String,
    note: String,
}

/// Single numbers side by side. Returns where they end.
fn tiles(app: &App, ui: &mut Ui, place: Rect, y: f32, name: &str, tiles: &[Tile]) -> f32 {
    // The notes of the larger set are longer.
    let narrowest = if tiles.len() > 4 { 162.0 } else { 150.0 };
    let most = ((place.width() + GAP) / (narrowest + GAP)) as usize;
    // Full rows look better than one that is left alone.
    let columns = if most >= tiles.len() { tiles.len() } else { tiles.len().div_ceil(2).min(most).max(1) };
    let wide = (place.width() + GAP) / columns as f32;
    for (i, tile) in tiles.iter().enumerate() {
        let corner = pos2(place.left() + wide * (i % columns) as f32, y + (TILE + GAP) * (i / columns) as f32);
        let rect = Rect::from_min_size(corner, vec2(wide - GAP, TILE));
        card(app, ui, rect, &format!("{name} {i}"), |ui, inside, _| {
            let inside = inside.expand2(vec2(4.0, 0.0));
            let at = inside.min + vec2(0.0, 22.0);
            line(ui.painter(), at, Align2::LEFT_CENTER, tile.name, regular(13.0), t::SECOND, inside.width());
            let size = if tile.value.len() > 9 { 20.0 } else { 27.0 };
            let value = at + vec2(0.0, 28.0);
            line(ui.painter(), value, Align2::LEFT_CENTER, &tile.value, heavy(size), t::TEXT, inside.width());
            let note = at + vec2(0.0, 56.0);
            line(ui.painter(), note, Align2::LEFT_CENTER, &tile.note, regular(12.0), t::MUTED, inside.width());
        });
    }
    y + (TILE + GAP) * tiles.len().div_ceil(columns) as f32
}

/// Places for two cards: side by side if there is room, else below each other. Returns
/// where they end.
fn pair(place: Rect, y: f32, share: f32, tall: [f32; 2]) -> ([Rect; 2], f32) {
    let corner = pos2(place.left(), y);
    if place.width() < BROAD {
        let first = Rect::from_min_size(corner, vec2(place.width(), tall[0]));
        let second = Rect::from_min_size(first.left_bottom() + vec2(0.0, GAP), vec2(place.width(), tall[1]));
        return ([first, second], second.bottom() + GAP);
    }
    let tall = tall[0].max(tall[1]);
    let first = Rect::from_min_size(corner, vec2((place.width() * share).round(), tall));
    let second = Rect::from_min_max(first.right_top() + vec2(GAP, 0.0), pos2(place.right(), first.bottom()));
    ([first, second], first.bottom() + GAP)
}

fn plural(count: usize, one: &str) -> String {
    format!("{} {one}{}", grouped(count as u64), if count == 1 { "" } else { "s" })
}

fn days_of(period: Period) -> &'static str {
    if period == Period::Week { "7" } else { "30" }
}

/// What to say about the time before.
fn compared(listening: &Listening, period: Period) -> String {
    if let Some(before) = listening.before {
        let days = days_of(period);
        let (now, then) = (listening.totals.ms, before.ms);
        return match now.abs_diff(then) {
            ..30_000 => format!("As much as in the {days} days before"),
            more if now > then => format!("{} more than in the {days} days before", spoken(more)),
            less => format!("{} less than in the {days} days before", spoken(less)),
        };
    }
    format!("About {} a day", spoken(listening.totals.ms / listening.days.max(1) as u64))
}

/// What was heard in Rustle. Returns where it ends.
fn here(app: &App, ui: &mut Ui, place: Rect, out: &mut Actions) -> f32 {
    let (listening, period) = (&app.stats.listening, app.stats.period);
    let about = match &*listening.since {
        "" => "Counted on this PC only".to_owned(),
        since => format!("Counted on this PC only, since {since}"),
    };
    let (mut y, switch) = head(ui, place, "In Rustle", &about);
    if listening.since.is_empty() {
        let rect = Rect::from_min_size(pos2(place.left(), y), vec2(place.width(), 150.0));
        card(app, ui, rect, "nothing yet", |ui, inside, _| {
            t::mark(ui.painter(), inside.center() - vec2(0.0, 26.0), 46.0, None);
            let text = "Play a few songs, and your numbers grow here.";
            let at = inside.center() + vec2(0.0, 30.0);
            line(ui.painter(), at, Align2::CENTER_CENTER, text, regular(14.0), t::SECOND, inside.width());
        });
        return rect.bottom();
    }
    let chosen = PERIODS.iter().position(|it| *it == period).unwrap_or(0);
    if let Some(i) = choice(app, ui, switch, "of listening", &["7 days", "30 days", "All time"], chosen) {
        out.push(Action::Period(PERIODS[i]));
    }
    // Another period makes the charts grow once more.
    let changed = app.stats.since.elapsed().as_secs_f32();
    let again = |motion: Motion| Motion { since: motion.since.min(changed), ..motion };
    let totals = listening.totals;

    let rect = Rect::from_min_size(pos2(place.left(), y), vec2(place.width(), 344.0));
    card(app, ui, rect, "time", |ui, inside, motion| {
        let words = |at: Pos2, text: &str, font: egui::FontId, color: Color32| {
            line(ui.painter(), at, Align2::LEFT_CENTER, text, font, color, inside.width());
        };
        let at = inside.min + vec2(0.0, 27.0);
        let title = if listening.is_estimated { "Time listened, about" } else { "Time listened" };
        words(at, title, regular(13.5), t::SECOND);
        let shown = spoken(motion.counted(ui, "time", totals.ms as f64) as u64);
        words(at + vec2(-2.0, 41.0), &shown, heavy(50.0), t::TEXT);
        words(at + vec2(0.0, 80.0), &compared(listening, period), regular(13.0), t::SECOND);
        let plot = Rect::from_min_max(inside.min + vec2(0.0, 126.0), inside.max - vec2(0.0, 12.0));
        charts::columns(ui, plot, &listening.columns, again(motion));
    });
    y = rect.bottom() + GAP;

    let more = |now: usize, then: Option<usize>| match then {
        Some(then) if now > then => format!("{} more than before", grouped((now - then) as u64)),
        Some(then) if now < then => format!("{} fewer than before", grouped((then - now) as u64)),
        Some(_) => "As many as before".into(),
        None => "Heard to the end".into(),
    };
    let all = totals.songs + totals.skipped;
    let share = (100 * totals.skipped + all / 2).checked_div(all).unwrap_or(0);
    let new = match listening.new_artists {
        None => String::new(),
        Some(0) => "No new ones".into(),
        Some(1) => "1 new one".into(),
        Some(new) => format!("{} new ones", grouped(new as u64)),
    };
    let row = [
        Tile {
            name: "Songs",
            value: grouped(totals.songs as u64),
            note: more(totals.songs, listening.before.map(|before| before.songs)),
        },
        Tile { name: "Artists", value: grouped(totals.artists as u64), note: new },
        Tile {
            name: "Days in a row",
            value: listening.streak.0.to_string(),
            note: format!("At most {}", listening.streak.1),
        },
        Tile { name: "Skipped", value: format!("{share} %"), note: plural(totals.skipped, "song") },
    ];
    y = tiles(app, ui, place, y, "in rustle", &row);

    let share = 0.57;
    let inner = if place.width() < BROAD { place.width() } else { place.width() * share } - 2.0 * PAD;
    let tall = [66.0 + charts::heat_height(inner) + 70.0, 74.0 + BAR * listening.artists.len().max(3) as f32];
    let ([left, right], end) = pair(place, y, share, tall);
    card(app, ui, left, "hours", |ui, inside, motion| {
        let about = listening.favourite_time().map(|(day, hour)| format!("Mostly on {day}s around {hour}:00"));
        titled(ui, inside, "When you listen", &about.unwrap_or_default());
        let plot = Rect::from_min_max(inside.min + vec2(0.0, 66.0), inside.max);
        charts::heat(ui, plot, &listening.hours, again(motion));
        let wide = inside.width() / 4.0;
        for (i, (name, share)) in listening.times_of_day().into_iter().enumerate() {
            let at = inside.left_bottom() + vec2(wide * i as f32, -50.0);
            line(ui.painter(), at, Align2::LEFT_CENTER, name, regular(12.5), t::SECOND, wide - 8.0);
            let share = motion.counted(ui, ("share", i), share as f64).round();
            let value = at + vec2(0.0, 21.0);
            line(ui.painter(), value, Align2::LEFT_CENTER, &format!("{share} %"), heavy(18.0), t::TEXT, wide - 8.0);
        }
    });
    card(app, ui, right, "artists", |ui, inside, motion| {
        titled(ui, inside, "Artists you heard most", "By time");
        let most = listening.artists.first().map_or(1, |(_, ms)| *ms).max(1) as f32;
        let entries =
            listening.artists.iter().map(|(name, ms)| Entry { name, value: spoken(*ms), part: *ms as f32 / most });
        let plot = Rect::from_min_max(inside.min + vec2(0.0, 64.0), inside.max);
        // Only the names are known here. Without a page to a name, a search has to do.
        let page = |i: usize| app.artist_page(&listening.artists[i].0);
        let clicked = charts::bars(ui, plot, entries, again(motion), |i, response, row| {
            let card = Card { look: Look::Round, ..Card::named(&listening.artists[i].0, page(i)) };
            right_click(ui, response, row, |ui| card_menu(app, ui, &card, out));
        });
        if let Some(i) = clicked {
            out.push(Action::Open(View::Page(page(i))));
        }
    });

    let source = Source::Mix(MOST_PLAYED.into());
    let count = |uri| listening.songs.iter().find(|(song, _)| *song == uri).map(|(_, count)| *count);
    let note = |i: usize| {
        let track = app.pages.get(&source)?.tracks.get(i)?;
        Some(match count(track.uri)? {
            1 => "once".to_owned(),
            2 => "twice".to_owned(),
            count => format!("{count} times"),
        })
    };
    songs(app, ui, place, end + 14.0, "Songs you played most", &source, 4, note, out)
}

/// The first songs of a page in columns, with a title that leads to all of them. Returns
/// where they end.
#[allow(clippy::too_many_arguments)]
fn songs(
    app: &App,
    ui: &mut Ui,
    place: Rect,
    y: f32,
    title: &str,
    source: &Source,
    rows: usize,
    note: impl Fn(usize) -> Option<String>,
    out: &mut Actions,
) -> f32 {
    let Some(page) = app.pages.get(source).filter(|page| !page.tracks.is_empty()) else { return y };
    let at = pos2(place.left(), y + 16.0);
    let words = line(ui.painter(), at, Align2::LEFT_CENTER, title, bold(16.5), t::TEXT, place.width() - 200.0);
    let button = |i: f32| Rect::from_min_size(pos2(words.right() + 16.0 + 84.0 * i, y + 2.0), vec2(76.0, 28.0));
    let id = |what: &str| format!("{what} {}", title.to_lowercase());
    for (i, (name, action)) in
        [("Play", Action::PlayAll(source.clone())), ("Show all", Action::Open(View::Page(source.clone())))]
            .into_iter()
            .enumerate()
    {
        let ui = &layer(ui, id(name), 1.0);
        if text_button(ui, button(i as f32), name, false, 1.0) {
            out.push(action);
        }
    }
    let columns = ((place.width() / 300.0) as usize).clamp(1, 4);
    let wide = (place.width() + 10.0) / columns as f32;
    let count = page.tracks.len().min(columns * rows);
    let lines = count.div_ceil(columns);
    let top = y + 44.0;
    for (i, track) in page.tracks.iter().take(count).enumerate() {
        // Down first, as in a ranking.
        let at = vec2((i / lines) as f32 * wide, (i % lines) as f32 * (ROW + 6.0));
        let row = Rect::from_min_size(pos2(place.left(), top) + at, vec2(wide - 10.0, ROW));
        if !ui.is_rect_visible(row) {
            continue;
        }
        let since = seen(app, ui, &id(&i.to_string()));
        let come = if app.reduced { 1.0 } else { ease_out((since - 0.03 * i as f32) / 0.4) };
        if come < 1.0 {
            ui.ctx().request_repaint();
        }
        let ui = &mut layer(ui, (title, i), come);
        ui.painter().rect_filled(row, 11.0, Color32::from_white_alpha(9));
        let number = pos2(row.left() + 19.0, row.center().y);
        let font = bold(if i < 9 { 14.5 } else { 13.0 });
        line(ui.painter(), number, Align2::CENTER_CENTER, &(i + 1).to_string(), font, t::SECOND, 30.0);
        let play = Action::PlayPage(source.clone(), Some(i));
        let song = SongLine { label: title, play, added: None, from: Some((source.clone(), i)), note: note(i) };
        song_line(app, ui, row.with_min_x(row.left() + 32.0), track, song, out);
    }
    top + lines as f32 * (ROW + 6.0)
}

/// What Spotify counted. Returns where it ends.
fn there(app: &App, ui: &mut Ui, place: Rect, out: &mut Actions) -> f32 {
    let (y, switch) = head(ui, place, "On Spotify", "Counted by Spotify, on all your devices");
    let span = app.stats.span;
    let chosen = SPANS.iter().position(|it| *it == span).unwrap_or(0);
    if let Some(i) = choice(app, ui, switch, "of favourites", &["4 weeks", "6 months", "All time"], chosen) {
        out.push(Action::Span(SPANS[i]));
    }
    favourites(app, ui, place, y, span, out)
}

/// The artists and songs that Spotify counted most often. Returns where they end.
pub fn favourites(app: &App, ui: &mut Ui, place: Rect, y: f32, span: Span, out: &mut Actions) -> f32 {
    // The favourites of another time stay on screen until the new ones are here.
    let memory = Id::unique(("shown span", *app.view() == View::Stats));
    let answer = app.stats.favourites.get(&span);
    let before = ui.data(|data| data.get_temp::<Span>(memory));
    let shown = if answer.is_some() { Some(span) } else { before };
    let waits =
        ui.ctx().animate_bool_with_time(memory.with("waits"), answer.is_none(), if app.reduced { 0.0 } else { 0.2 });
    let Some((shown, answer)) = shown.and_then(|span| Some((span, app.stats.favourites.get(&span)?))) else {
        return shimmer(ui, place, y);
    };
    let favourites = match answer {
        Err(reason) => {
            let rect = Rect::from_min_size(pos2(place.left(), y), vec2(place.width(), 84.0));
            card(app, ui, rect, "no favourites", |ui, inside, _| {
                let at = inside.left_center();
                let room = inside.width() - 130.0;
                t::lines(ui.painter(), at, Align2::LEFT_CENTER, reason, regular(14.0), t::SECOND, room);
                let button = Rect::from_center_size(inside.right_center() - vec2(52.0, 0.0), vec2(104.0, 34.0));
                if text_button(ui, button, "Try again", false, 1.0) {
                    out.push(Action::RetryFavourites);
                }
            });
            return rect.bottom() + GAP;
        }
        Ok(favourites) if favourites.artists.is_empty() && favourites.songs.is_empty() => {
            let at = pos2(place.left() + 4.0, y + 14.0);
            let text = "Spotify has not counted enough yet. Come back after a few days of music.";
            line(ui.painter(), at, Align2::LEFT_CENTER, text, regular(14.0), t::SECOND, place.width());
            return y + 40.0;
        }
        Ok(favourites) => favourites,
    };
    ui.data_mut(|data| data.insert_temp(memory, shown));
    let ui = &mut layer(ui, "favourites", 1.0 - 0.6 * waits);
    let y = artists(app, ui, place, y, favourites, shown, out);
    songs(app, ui, place, y + 10.0, "Songs", &top_songs(shown), 5, |_| None, out)
}

/// Places for things that are still on their way.
fn shimmer(ui: &Ui, place: Rect, y: f32) -> f32 {
    let time = ui.input(|input| input.time);
    let count = (place.width() / 128.0) as usize;
    let step = place.width() / count.max(1) as f32;
    for i in 0..count {
        let center = pos2(place.left() + step * (i as f32 + 0.5), y + 56.0);
        anim::waiting(ui.painter(), Rect::from_center_size(center, Vec2::splat(96.0)), 48.0, time);
        anim::waiting(ui.painter(), Rect::from_center_size(center + vec2(0.0, 68.0), vec2(84.0, 12.0)), 4.0, time);
    }
    ui.ctx().request_repaint_after(Duration::from_millis(33));
    y + 150.0
}

/// The first artist in large, the others beside. Returns where they end.
fn artists(app: &App, ui: &mut Ui, place: Rect, y: f32, favourites: &Favourites, span: Span, out: &mut Actions) -> f32 {
    const LARGE: f32 = 196.0;
    const SMALL: f32 = 76.0;
    const TALL: f32 = SMALL + 48.0;
    let Some(first) = favourites.artists.first() else { return y };
    let place = Rect::from_min_size(pos2(place.left(), y), vec2(place.width(), LARGE + 58.0));
    let motion = Motion { since: seen(app, ui, &format!("top artists {span:?}")), reduced: app.reduced };
    let one = |ui: &mut Ui, artist: &Artist, rank: usize, art: Rect, out: &mut Actions| {
        let grown = motion.grown(ui, 0.05 * rank as f32);
        let ui = &mut layer(ui, ("artist", rank), grown);
        let whole = Rect::from_min_max(art.min, art.max + vec2(0.0, 44.0));
        let response = press(ui, whole, ("artist", rank), &format!("{}. {}", rank + 1, artist.name), 14.0);
        let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
        let size = art.width() * (0.8 + 0.2 * grown) + 5.0 * lit;
        let art = Rect::from_center_size(art.center() - vec2(0.0, 3.0 * lit), Vec2::splat(size));
        if rank == 0 {
            anim::glow(ui.painter(), art.center(), size * 0.85, t::COPPER.gamma_multiply(0.30));
        }
        shaped_cover(app, ui, art, size / 2.0, &artist.images, out);
        // The place in the ranking sits on the edge of the picture.
        let radius = if rank == 0 { 19.0 } else { 12.0 };
        let sign = art.center() + Vec2::angled(2.35) * (size / 2.0 - 2.0);
        ui.painter().circle_filled(sign, radius + 2.5, t::PANEL);
        ui.painter().circle_filled(sign, radius, if rank == 0 { t::COPPER } else { t::ACTIVE });
        let color = if rank == 0 { t::ON_COPPER } else { t::TEXT };
        let font = bold(radius * 1.05);
        line(ui.painter(), sign, Align2::CENTER_CENTER, &(rank + 1).to_string(), font, color, 40.0);
        let font = if rank == 0 { bold(17.0) } else { regular(13.0) };
        let at = pos2(whole.center().x, whole.bottom() - if rank == 0 { 16.0 } else { 26.0 });
        let color = t::mix(t::TEXT, t::APRICOT, lit);
        line(ui.painter(), at, Align2::CENTER_CENTER, &artist.name, font, color, whole.width() + 18.0);
        right_click(ui, &response, whole, |ui| card_menu(app, ui, &Card::artist(artist), out));
        if response.clicked() {
            out.push(Action::Open(View::Page(Source::Item(artist.uri))));
        }
    };
    let art = Rect::from_min_size(place.min + vec2(8.0, 6.0), Vec2::splat(LARGE));
    if ui.is_rect_visible(place) {
        one(ui, first, 0, art, out);
        let rest = Rect::from_min_max(pos2(art.right() + 26.0, place.top() + 2.0), place.max);
        let columns = ((rest.width() / 104.0) as usize).max(1);
        let step = rest.width() / columns as f32;
        for (i, artist) in favourites.artists.iter().skip(1).take(2 * columns).enumerate() {
            let center =
                pos2(rest.left() + step * ((i % columns) as f32 + 0.5), rest.top() + TALL * (i / columns) as f32);
            let art = Rect::from_center_size(center + vec2(0.0, SMALL / 2.0 + 4.0), Vec2::splat(SMALL));
            one(ui, artist, i + 1, art, out);
        }
    }
    place.bottom()
}

/// What is in the library. Returns where it ends.
fn library(app: &App, ui: &mut Ui, place: Rect, out: &mut Actions) -> f32 {
    let all = &app.stats.collection;
    let liked = app.pages.get(&Source::Liked);
    let failed = liked.and_then(|page| page.failed.as_deref());
    let is_here = liked.is_some_and(|page| page.complete);
    let about = if is_here { "Everything you have saved on Spotify" } else { failed.unwrap_or("Still loading ...") };
    let (y, beside) = head(ui, place, "Your library", about);
    let again = Rect::from_min_max(pos2(beside.right() - 104.0, beside.top()), beside.max);
    if failed.is_some() && text_button(ui, again, "Try again", false, 1.0) {
        out.push(Action::Retry(Source::Liked));
    }
    let albums = match &app.albums {
        Some(Ok(albums)) => grouped(albums.len() as u64),
        _ => "...".into(),
    };
    let average = Length((all.ms / all.songs.max(1) as u64) as u32);
    let own = app.playlists.iter().filter(|playlist| playlist.owned).count();
    let row = [
        Tile {
            name: "Liked songs",
            value: grouped(all.songs as u64),
            note: format!("{} in the last 30 days", grouped(all.recent as u64)),
        },
        Tile { name: "Playing time", value: spoken(all.ms), note: "To hear all of them once".into() },
        Tile { name: "Average length", value: average.to_string(), note: "Of your liked songs".into() },
        Tile { name: "Artists", value: grouped(all.artists as u64), note: "Among your liked songs".into() },
        Tile { name: "Albums", value: albums, note: "Saved".into() },
        Tile { name: "Playlists", value: grouped(app.playlists.len() as u64), note: format!("{own} of your own") },
    ];
    let mut y = tiles(app, ui, place, y, "library", &row);
    if all.songs == 0 {
        return y;
    }

    const CHART: f32 = 264.0;
    let (has_decades, has_growth) = (!all.decades.is_empty(), !all.growth.is_empty());
    let whole = Rect::from_min_size(pos2(place.left(), y), vec2(place.width(), CHART));
    let ([left, right], end) = match (has_decades, has_growth) {
        (true, true) => pair(place, y, 0.5, [CHART; 2]),
        (false, false) => ([whole; 2], y),
        _ => ([whole; 2], whole.bottom() + GAP),
    };
    y = end;
    if has_decades {
        card(app, ui, left, "decades", |ui, inside, motion| {
            let best = all.decades.iter().max_by_key(|(_, songs)| *songs);
            let about = best.map_or(String::new(), |(year, _)| format!("Mostly from the {year}s"));
            titled(ui, inside, "How old your music is", &about);
            let decades: Vec<(String, usize)> =
                all.decades.iter().map(|(year, songs)| (format!("{year}s"), *songs)).collect();
            let plot = Rect::from_min_max(inside.min + vec2(0.0, 62.0), inside.max - vec2(0.0, 12.0));
            // Decades with only a few songs have no mix.
            let mix = |i: usize| Source::Mix(format!("Your {}", decades[i].0));
            let leads = |i: usize| app.pages.contains_key(&mix(i));
            if let Some(i) = charts::counts(ui, plot, &decades, "liked songs", motion, leads) {
                out.push(Action::Open(View::Page(mix(i))));
            }
        });
    }
    if has_growth {
        card(app, ui, right, "growth", |ui, inside, motion| {
            let best = all.best_month.as_ref();
            let about = best.map(|(month, songs)| format!("{} in {month} alone", plural(*songs, "song")));
            titled(ui, inside, "How your liked songs grew", &about.unwrap_or_default());
            let plot = Rect::from_min_max(inside.min + vec2(0.0, 62.0), inside.max - vec2(0.0, 12.0));
            let point = |at, songs| [plural(songs, "song"), month_of(at)];
            charts::area(ui, plot, &all.growth, &all.calendar, motion, point);
        });
    }

    let tall = [74.0 + BAR * all.most_liked.len().max(1) as f32, 72.0 + 58.0 * all.records.len() as f32];
    let ([left, right], end) = pair(place, y, 0.5, tall);
    card(app, ui, left, "most liked", |ui, inside, motion| {
        titled(ui, inside, "Artists you like most", "By liked songs");
        let most = all.most_liked.first().map_or(1, |artist| artist.songs) as f32;
        let entries = all.most_liked.iter().map(|artist| Entry {
            name: &artist.name,
            value: plural(artist.songs, "song"),
            part: artist.songs as f32 / most,
        });
        let plot = Rect::from_min_max(inside.min + vec2(0.0, 64.0), inside.max);
        let page = |i: usize| all.most_liked[i].uri.map(Source::Item);
        let clicked = charts::bars(ui, plot, entries, motion, |i, response, row| {
            let Some(page) = page(i) else { return };
            let card = Card { look: Look::Round, ..Card::named(&all.most_liked[i].name, page) };
            right_click(ui, response, row, |ui| card_menu(app, ui, &card, out));
        });
        if let Some(page) = clicked.and_then(page) {
            out.push(Action::Open(View::Page(page)));
        }
    });
    card(app, ui, right, "records", |ui, inside, _| {
        titled(ui, inside, "Songs that stand out", "Among your liked songs");
        for (i, record) in all.records.iter().enumerate() {
            let top = inside.top() + 64.0 + 58.0 * i as f32;
            let row = Rect::from_min_size(pos2(inside.left() - 10.0, top), vec2(inside.width() + 20.0, ROW));
            let ui = &mut layer(ui, ("record", i), 1.0);
            let play = Action::PlayPage(Source::Liked, Some(record.index));
            let note = Some(format!("{}, {}", record.what, record.why));
            let from = Some((Source::Liked, record.index));
            let song = SongLine { label: record.what, play, added: None, from, note };
            song_line(app, ui, row, &record.track, song, out);
        }
    });
    end
}

/// The way here from Home.
pub fn invitation(ui: &Ui, at: Pos2, out: &mut Actions) {
    let rect = Rect::from_center_size(at, Vec2::splat(30.0));
    let response = press(ui, rect, "statistics", "Open statistics", 9.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    t::icon(ui.painter(), Icon::Chart, rect.center(), 15.0 + lit, t::mix(t::SECOND, t::COPPER, lit));
    if response.clicked() {
        out.push(Action::Open(View::Stats));
    }
}
