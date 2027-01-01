//! The words to the song that is playing. The current line grows and lights up, and the
//! others glide past one after the other.

use std::sync::Arc;

use eframe::egui::epaint::{TextShape, emath::TSTransform};
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Galley, Id, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use rustle_core::{Track, Uri};
use rustle_spotify::Lyrics;

use crate::anim::{self, arrive, ease_out};
use crate::app::{Action, App, Meaning, Words};
use crate::languages;
use crate::menu::Menu;
use crate::theme::{self as t, Icon, bold, heavy, line, regular};
use crate::ui::{Actions, cover, handle, layer, leafed, messages, names, press, song_heart, text_button};

/// Room above the words if the cover does not fit beside them.
const HEADER: f32 = 76.0;
/// Lines get ready a little before they are sung.
const AHEAD: f32 = 180.0;
/// Seconds that a line takes to its new place, and how much later the one below it leaves.
const GLIDE: f64 = 1.1;
const LATER: f64 = 0.045;
/// Seconds after which the page follows the song again.
const HAND: f64 = 3.0;
const SMALL: f32 = 0.80;
const GAP: f32 = 26.0;
const INTERLUDE: f32 = 48.0;
/// Where the current line begins, as a part of the height, with and without buttons above it.
const FOCUS: f32 = 0.37;
const FOCUS_SMALL: f32 = 0.26;
/// Seconds until the buttons leave the full screen.
const REST: f32 = 2.5;
/// As many lines as can be shared at once. More would no longer be a quote.
pub const MOST_LINES: usize = 5;

pub fn page(app: &App, ui: &mut Ui, rect: Rect, time: f64, out: &mut Actions) {
    scenery(app, ui, rect);
    let Some(track) = app.queue.current() else {
        note(ui, rect, "Nothing is playing", "Play a song to see its lyrics here.");
        return;
    };
    if !app.settings.lyrics {
        return offer(ui, rect, out);
    }
    let roomy = is_roomy(rect);
    let body = if roomy {
        let side = Rect::from_min_size(rect.min, vec2((rect.width() * 0.40).min(520.0), rect.height()));
        portrait(app, ui, side, track, out);
        Rect::from_min_max(pos2(side.right(), rect.top()), rect.max)
    } else {
        small_header(app, ui, Rect::from_min_size(rect.min, vec2(rect.width(), HEADER)), track, out);
        Rect::from_min_max(rect.min + vec2(20.0, HEADER), rect.max)
    };
    match &app.words {
        Some((song, words)) if *song == track.uri => match words {
            Words::Asked => waiting(ui, body, time),
            Words::Here(lyrics) => {
                {
                    let ui = &mut layer(ui, "lines", arrive(ui, app.words_at, 0.0, app.reduced));
                    let page = ui.clip_rect();
                    ui.set_clip_rect(body.intersect(page));
                    let taken = roomy.then(|| taken(app, rect, track));
                    lines(app, ui, &Space { body, page, taken }, track, lyrics, time, out);
                }
                buttons(app, ui, rect, track, lyrics, out);
                return;
            }
            Words::Missing => {
                note(ui, body, "No lyrics for this song", "Spotify has none for it.");
            }
            Words::Failed(reason) => {
                let end = note(ui, body, "The lyrics did not arrive", reason);
                let button = Rect::from_center_size(pos2(body.center().x, end + 35.0), vec2(120.0, 38.0));
                if text_button(ui, button, "Try again", false, 1.0) {
                    out.push(Action::RetryLyrics);
                }
            }
        },
        _ => waiting(ui, body, time),
    }
    full_screen(app, ui, rect, 1.0, out);
}

/// Whether there is room for the cover beside the words.
fn is_roomy(rect: Rect) -> bool {
    rect.width() >= 760.0 && rect.height() >= 400.0
}

/// The colors of the cover, flowing behind everything. From song to song they blend.
fn scenery(app: &App, ui: &Ui, rect: Rect) {
    let images = app.queue.current().map(|track| &track.album.images[..]).unwrap_or_default();
    let wanted = images.iter().find_map(|image| app.washes.get(&image.url)).unwrap_or(&anim::PLAIN);
    let shown = anim::blend(ui, Id::unique("wash"), wanted, app.reduced);
    let radius = if app.immersed { 0.0 } else { 14.0 };
    let time = if app.reduced { 0.0 } else { anim::clock(ui, Id::unique("lyrics scenery"), 1.6) };
    anim::flow(ui.painter(), rect, radius, &shown, time);
}

/// The cover, as large as fits, with the song below it. It rests a little smaller in a pause.
fn portrait(app: &App, ui: &mut Ui, rect: Rect, track: &Track, out: &mut Actions) {
    let side = (rect.width() - 76.0).min(rect.height() - 190.0);
    let time = if app.reduced { 0.0 } else { 0.35 };
    let awake = ease_out(ui.ctx().animate_bool_with_time(Id::unique("awake"), app.playing, time));
    let center = pos2(rect.left() + 38.0 + side / 2.0, rect.center().y - 44.0);
    let come = arrive(ui, app.song_at, 0.0, app.reduced);
    let art = Rect::from_center_size(center, Vec2::splat(side * (0.90 + 0.10 * awake) * (0.96 + 0.04 * come)));
    let shade = Color32::from_black_alpha(130).gamma_multiply(0.5 + 0.5 * awake);
    anim::glow(ui.painter(), art.center() + vec2(0.0, side * 0.10), side * 0.86, shade);
    cover(app, ui, art, &track.album.images, out);
    let at = pos2(rect.left() + 38.0, center.y + side / 2.0 + 34.0);
    let whole = Rect::from_min_max(center - Vec2::splat(side / 2.0), pos2(at.x + side, at.y + 40.0));
    handle(app, ui, "lyrics song", whole, track, out);
    line(ui.painter(), at, Align2::LEFT_CENTER, &track.name, heavy(23.0), t::TEXT, side - 44.0);
    let quiet = Color32::from_white_alpha(185);
    names(ui, "lyrics artist", at + vec2(0.0, 28.0), &track.artists, 15.5, quiet, side - 44.0, out);
    song_heart(app, ui, pos2(at.x + side - 14.0, at.y + 12.0), 22.0, track, true, out);
}

fn small_header(app: &App, ui: &mut Ui, rect: Rect, track: &Track, out: &mut Actions) {
    let art = Rect::from_center_size(pos2(rect.left() + 44.0, rect.center().y), Vec2::splat(46.0));
    cover(app, ui, art, &track.album.images, out);
    let at = art.right_center() + vec2(14.0, 0.0);
    let latin = app.latin.as_ref().is_some_and(|(song, _)| *song == track.uri);
    // As far as the buttons beside it, or what stands there while lines are chosen.
    let wide = rect.width()
        - if app.quote.is_some() {
            365.0
        } else if latin {
            350.0
        } else {
            242.0
        };
    handle(app, ui, "lyrics song", Rect::from_min_max(art.min, pos2(at.x + wide, art.bottom())), track, out);
    line(ui.painter(), at - vec2(0.0, 10.0), Align2::LEFT_CENTER, &track.name, bold(16.0), t::TEXT, wide);
    names(ui, "lyrics artist", at + vec2(0.0, 12.0), &track.artists, 13.0, t::SECOND, wide, out);
}

/// A button like a piece of frosted glass.
pub fn glass(ui: &Ui, rect: Rect, label: &str, icon: Option<Icon>, strong: bool, opacity: f32) -> bool {
    pane(ui, rect, label, icon, strong, opacity).on_hover_text(label).clicked()
}

fn pane(ui: &Ui, rect: Rect, label: &str, icon: Option<Icon>, strong: bool, opacity: f32) -> Response {
    let response = press(ui, rect, label, label, 12.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    let down = if response.is_pointer_button_down_on() { 2.0 } else { 0.0 };
    let place = rect.shrink(down);
    let (ground, color) = match strong {
        true => (Color32::from_white_alpha(225).gamma_multiply(0.92 + 0.08 * lit), t::WINDOW),
        false => (Color32::from_white_alpha(26).gamma_multiply(1.0 + 0.9 * lit), t::TEXT),
    };
    let color = color.gamma_multiply(opacity);
    ui.painter().rect_filled(place, 12.0, ground.gamma_multiply(opacity));
    match icon {
        Some(icon) => t::icon(ui.painter(), icon, place.center(), 15.0, color),
        None => {
            line(ui.painter(), place.center(), Align2::CENTER_CENTER, label, bold(13.5), color, rect.width());
        }
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Where the buttons are in a large window. Lines keep away from it, also above it: one that
/// has gone must not come back there.
fn taken(app: &App, rect: Rect, track: &Track) -> Rect {
    let has_latin = app.latin.as_ref().is_some_and(|(song, _)| *song == track.uri);
    let wide = if app.quote.is_some() {
        340.0
    } else if has_latin {
        318.0
    } else {
        210.0
    };
    Rect::from_min_max(rect.right_top() + vec2(-wide, -rect.height()), rect.right_top() + vec2(0.0, 56.0))
}

/// On the whole screen, the buttons leave when the pointer rests.
fn buttons(app: &App, ui: &Ui, rect: Rect, track: &Track, lyrics: &Lyrics, out: &mut Actions) {
    let is_used = app.quote.is_some() || egui::Popup::is_any_open(ui.ctx());
    let resting = app.immersed && !is_used && ui.input(|input| input.pointer.time_since_last_movement()) > REST;
    let shown = 1.0 - ui.ctx().animate_bool_responsive(Id::unique("resting"), resting);
    full_screen(app, ui, rect, shown, out);
    let y = rect.top() + 38.0;
    let place =
        |right: f32, wide: f32| Rect::from_min_size(pos2(rect.right() - right - wide, y - 18.0), vec2(wide, 36.0));
    let Some((from, to)) = app.quote else {
        if glass(ui, place(66.0, 36.0), "Share", Some(Icon::Share), false, shown) {
            out.push(Action::Quote(Some((0, 0))));
        }
        // The name of the song needs the room more than this word does.
        let (icon, wide) = if is_roomy(rect) { (None, 100.0) } else { (Some(Icon::Translate), 36.0) };
        translate_button(app, ui, place(110.0, wide), icon, lyrics, shown, out);
        let on = app.settings.romanize;
        let has = app.latin.as_ref().is_some_and(|(song, _)| *song == track.uri);
        if has && glass(ui, place(118.0 + wide, 100.0), "Romanize", None, on, shown) {
            out.push(Action::Romanize(!on));
        }
        return;
    };
    if glass(ui, place(66.0, 84.0), "Cancel", None, false, shown) {
        out.push(Action::Quote(None));
    }
    if from == to {
        let hint = format!("Pick up to {MOST_LINES} lines");
        line(ui.painter(), pos2(rect.right() - 166.0, y), Align2::RIGHT_CENTER, &hint, bold(13.5), t::TEXT, 170.0);
    } else if glass(ui, place(158.0, 106.0), "Copy lines", None, true, shown) {
        out.push(Action::Copy(quote(track, lyrics, from..to), "Lines copied, with a link to the song"));
        out.push(Action::Quote(None));
    }
}

/// Opens the choice of languages, and shows that a translation is on its way.
fn translate_button(
    app: &App,
    ui: &Ui,
    place: Rect,
    icon: Option<Icon>,
    lyrics: &Lyrics,
    shown: f32,
    out: &mut Actions,
) {
    let chosen = app.settings.translate.as_deref();
    let button = pane(ui, place, "Translate", icon, chosen.is_some(), shown);
    if app.meaning() == Meaning::Coming && !app.reduced {
        let part = (ui.input(|input| input.time) * 1.1).rem_euclid(1.0) as f32;
        let run = place.shrink2(vec2(place.width() * 0.16, 0.0));
        let wide = run.width() * 0.32;
        let from = egui::lerp(run.left()..=run.right() - wide, 0.5 - 0.5 * (part * std::f32::consts::TAU).cos());
        let color = t::RUST.gamma_multiply(shown);
        ui.painter().hline(from..=from + wide, place.bottom() - 6.0, Stroke::new(2.0, color));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
    }
    egui::Popup::menu(&button).show(|ui| {
        const WIDE: f32 = 272.0;
        if app.translating.is_unknown() {
            out.push(Action::Languages);
        }
        let menu = Menu::begin(ui, WIDE);
        if menu.plain_option(ui, "Do not translate", ("", t::MUTED), chosen.is_none()) {
            out.push(Action::Translate(None));
        }
        menu.gap(ui);
        egui::ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
            let menu = Menu::begin(ui, WIDE);
            for language in languages::choices(&app.region) {
                let about = match () {
                    () if lyrics.is_in(language.code) => ("original", t::MUTED),
                    () if lyrics.translation(language.code).is_some() => ("available", t::COPPER),
                    () => (language.own, t::MUTED),
                };
                if menu.plain_option(ui, language.name, about, chosen == Some(language.code)) {
                    out.push(Action::Translate(Some(language.code.into())));
                }
            }
        });
    });
    button.on_hover_text(app.about_translation());
}

fn full_screen(app: &App, ui: &Ui, rect: Rect, shown: f32, out: &mut Actions) {
    let place = Rect::from_center_size(pos2(rect.right() - 40.0, rect.top() + 38.0), Vec2::splat(36.0));
    let (label, icon) =
        if app.immersed { ("Leave full screen (Esc)", Icon::Shrink) } else { ("Full screen (F11)", Icon::Expand) };
    if glass(ui, place, label, Some(icon), false, shown) {
        out.push(Action::Immerse(!app.immersed));
    }
}

fn note(ui: &Ui, rect: Rect, title: &str, about: &str) -> f32 {
    let (p, at, wide) = (ui.painter(), rect.center(), rect.width() - 60.0);
    line(p, at - vec2(0.0, 14.0), Align2::CENTER_CENTER, title, heavy(26.0), t::TEXT, wide);
    let (below, color) = (at + vec2(0.0, 9.0), Color32::from_white_alpha(200));
    t::lines(p, below, Align2::CENTER_TOP, about, regular(14.0), color, wide).bottom()
}

/// Lyrics are off until the listener has read this.
fn offer(ui: &Ui, rect: Rect, out: &mut Actions) {
    let (p, at, wide) = (ui.painter(), rect.center() - vec2(0.0, 40.0), rect.width() - 60.0);
    line(p, at, Align2::CENTER_CENTER, "Sing along", heavy(38.0), t::TEXT, wide);
    let about = [
        "The lyrics come straight from Spotify, line by line with the music.",
        "Spotify does not offer them to independent apps and could object to this.",
    ];
    for (i, text) in about.into_iter().enumerate() {
        let at = at + vec2(0.0, 40.0 + 22.0 * i as f32);
        line(p, at, Align2::CENTER_CENTER, text, regular(14.5), Color32::from_white_alpha(200), wide);
    }
    let button = Rect::from_center_size(at + vec2(0.0, 116.0), vec2(170.0, 44.0));
    if text_button(ui, button, "Turn on lyrics", true, 1.0) {
        out.push(Action::Lyrics(true));
    }
}

fn waiting(ui: &Ui, body: Rect, time: f64) {
    for i in 0..5 {
        let wide = body.width() * [0.55, 0.42, 0.62, 0.36, 0.50][i];
        let at = body.min + vec2(24.0, body.height() * FOCUS_SMALL + 58.0 * i as f32);
        let breath = 0.5 + 0.5 * (time * 2.6 - i as f64 * 0.7).sin() as f32;
        let color = Color32::WHITE.gamma_multiply(0.07 + 0.08 * breath);
        ui.painter().rect_filled(Rect::from_min_size(at, vec2(wide, 28.0)), 9.0, color);
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
}

fn quote(track: &Track, lyrics: &Lyrics, range: std::ops::Range<usize>) -> String {
    let lines: Vec<&str> = lyrics.lines[range].iter().map(|line| &*line.text).filter(|text| !text.is_empty()).collect();
    format!("\u{201c}{}\u{201d}\n{} by {}\n{}", lines.join("\n"), track.name, track.artist_line(), track.uri.web_url())
}

/// The lines that are chosen after pressing on one more.
pub fn choose((from, to): (usize, usize), pressed: usize) -> (usize, usize) {
    if from == to {
        return (pressed, pressed + 1);
    }
    if pressed + 1 == to {
        return (from, pressed);
    }
    if pressed == from {
        return (from + 1, to);
    }
    let (first, last) = (from.min(pressed), to.max(pressed + 1));
    if last - first <= MOST_LINES { (first, last) } else { (pressed, pressed + 1) }
}

/// Where the page is, and where it came from.
#[derive(Clone)]
struct Glide {
    song: Uri,
    index: usize,
    /// How far the page had moved for each line when this way began, and how fast it went. The
    /// last one is for whoever provided the words, below all lines.
    from: Arc<[(f32, f32)]>,
    /// Where the line that is sung belonged in the last picture.
    to: f32,
    at: f64,
    is_up: bool,
    /// How much later each line leaves than the one in front of it.
    lag: f64,
    /// How far the listener has scrolled away, and when.
    hand: f32,
    hand_at: f64,
    /// The line that is being read, and which part of it has gone past.
    read: (usize, f32),
    /// The page does not follow the song now.
    is_held: bool,
}

impl Glide {
    /// How far the page has moved for this line, and how fast it goes.
    fn place(&self, line: usize, to: f32, time: f64) -> (f32, f32) {
        // Those in front leave first, or the others would run into them.
        let behind = if self.is_up { line as f64 - self.index as f64 } else { self.index as f64 - line as f64 };
        let late = self.lag * (behind + 1.0).clamp(0.0, 9.0);
        anim::pull(self.from[line], to, (time - self.at - late) as f32)
    }
}

/// One of the texts of a line.
struct Text {
    galley: Arc<Galley>,
    /// The distance to the text above it.
    gap: f32,
    /// How much of it is there, from 0 to 1.
    grown: f32,
    /// How bright it is, first while it waits and then while it is sung.
    strength: [f32; 2],
    /// Light runs through what is sung. A translation is only read.
    is_sung: bool,
}

impl Text {
    /// The height that it takes up in its line.
    fn room(&self) -> f32 {
        (self.gap + self.galley.size().y) * self.grown
    }
}

/// A line of the lyrics: the words, below them how they sound, and below that what they mean.
/// Music without words has no texts.
struct Row {
    texts: Vec<Text>,
    /// Where it begins on the page.
    top: f32,
    tall: f32,
}

impl Row {
    fn new(texts: Vec<Text>, top: f32) -> Self {
        let tall = if texts.is_empty() { INTERLUDE } else { texts.iter().map(Text::room).sum() };
        Self { texts, top, tall }
    }

    /// The texts from top to bottom, each with the middle of its left side and its size. The
    /// line as a whole has its middle at `middle`.
    ///
    /// A text begins where the one above it ends. While it opens or closes it grows together
    /// with its room, so that two texts never touch, not even for a moment.
    fn places(&self, middle: Pos2, scale: f32) -> impl Iterator<Item = (&Text, Pos2, f32)> {
        let mut end = -self.tall / 2.0;
        self.texts.iter().map(move |text| {
            end += text.room();
            let center = end - text.galley.size().y * text.grown / 2.0;
            (text, middle + vec2(0.0, center * scale), scale * text.grown)
        })
    }

    /// How far the letters are away from something else. Zero if they would touch it.
    fn distance(&self, middle: Pos2, scale: f32, other: Rect) -> f32 {
        let parts = self.places(middle, scale).flat_map(|(text, at, scale)| {
            let corner = at - vec2(0.0, text.galley.size().y * scale / 2.0);
            text.galley.rows.iter().map(move |row| {
                let place = row.rect();
                Rect::from_min_max(corner + place.min.to_vec2() * scale, corner + place.max.to_vec2() * scale)
            })
        });
        let apart = parts.map(|part| {
            let x = (other.left() - part.right()).max(part.left() - other.right()).max(0.0);
            let y = (other.top() - part.bottom()).max(part.top() - other.bottom()).max(0.0);
            x.hypot(y)
        });
        apart.fold(f32::INFINITY, f32::min)
    }
}

/// How far the song has come in a line, from 0 to 1.
fn part_of(lyrics: &Lyrics, index: usize, now: f32) -> f32 {
    let start = lyrics.lines[index].at as f32;
    let end = lyrics.lines.get(index + 1).map_or(start + 4000.0, |next| next.at as f32);
    ((now - start) / (end - start).max(1.0)).clamp(0.0, 1.0)
}

/// Where the lines are.
struct Space {
    body: Rect,
    page: Rect,
    /// The place of the buttons, if they are above the lines.
    taken: Option<Rect>,
}

fn smooth(part: f32) -> f32 {
    part * part * (3.0 - 2.0 * part)
}

/// All lines below each other, and how they fit into the page.
struct Sheet {
    rows: Vec<Row>,
    /// The height of all of them together.
    tall: f32,
    /// Where the line that is sung begins, and where the first one may begin at most.
    focus: f32,
    start: f32,
    /// How much of the page can be seen.
    room: f32,
    synced: bool,
}

impl Sheet {
    fn new(app: &App, ui: &Ui, space: &Space, room: f32, track: &Track, lyrics: &Lyrics) -> Self {
        let Space { body, taken, .. } = space;
        let wide = body.width() - 64.0;
        let size = (body.width() / 15.0).min(body.height() / 14.0).clamp(24.0, 58.0);
        let latin = app.latin.as_ref().filter(|(song, _)| *song == track.uri).map(|(_, lines)| lines);
        // The other lines move apart to make room.
        let is_open = app.settings.romanize && latin.is_some();
        // Soft at both ends, and without a jump if it turns round on its way.
        let open = smooth(ui.ctx().animate_bool(Id::unique("romanize"), is_open));
        let meaning = app.translating.language.as_deref().and_then(|language| lyrics.translation(language));
        let is_translated = matches!(app.meaning(), Meaning::Here(_));
        let apart = smooth(ui.ctx().animate_bool(Id::unique("translate"), is_translated));
        let tone = t::mix(Color32::WHITE, t::APRICOT, 0.6);
        let lay = |text: &str, font: FontId, color: Color32| ui.painter().layout(text.into(), font, color, wide);
        let mut rows: Vec<Row> = Vec::with_capacity(lyrics.lines.len());
        let mut tall = 0.0;
        for (i, one) in lyrics.lines.iter().enumerate() {
            let mut texts = Vec::with_capacity(3);
            if !one.text.is_empty() {
                let galley = lay(&one.text, heavy(size), Color32::PLACEHOLDER);
                texts.push(Text { galley, gap: 0.0, grown: 1.0, strength: [1.0, 1.0], is_sung: true });
                if let Some(sound) = latin.filter(|_| open > 0.01).and_then(|lines| lines.get(i)?.as_deref()) {
                    let galley = lay(sound, heavy(size * 0.52), Color32::PLACEHOLDER);
                    texts.push(Text { galley, gap: 5.0, grown: open, strength: [0.85, 0.80], is_sung: true });
                }
                let meaning = meaning.filter(|_| apart > 0.01).and_then(|meaning| meaning.lines.get(i));
                if let Some(meaning) = meaning.filter(|text| !text.is_empty()) {
                    let galley = lay(meaning, bold((size * 0.5).max(14.0)), tone);
                    texts.push(Text { galley, gap: 7.0, grown: apart, strength: [0.95, 0.95], is_sung: false });
                }
            }
            rows.push(Row::new(texts, tall));
            tall += rows[i].tall + GAP;
        }
        let (part, start) = if taken.is_some() { (FOCUS, 74.0) } else { (FOCUS_SMALL, 18.0) };
        Self { rows, tall, focus: body.height() * part, start, room, synced: lyrics.synced }
    }

    /// How far the page has moved when a line is at its place. One with a lot to read begins
    /// higher, so that all of it can be seen. Without times the page starts at the top and
    /// stays where the listener puts it.
    fn rest(&self, line: usize) -> f32 {
        if !self.synced {
            return self.eye();
        }
        let higher = self.focus + self.rows[line].tall + 18.0 - self.room;
        self.rows[line].top + higher.clamp(0.0, (self.focus - self.start).max(0.0))
    }

    /// How far above the usual place the listener reads.
    fn eye(&self) -> f32 {
        if self.synced { 0.0 } else { self.focus - self.start }
    }

    /// The line that is read when the page has moved so far, and which part of it has gone past.
    fn read(&self, moved: f32) -> (usize, f32) {
        let height = moved - self.eye();
        let line = self.rows.iter().rposition(|row| row.top <= height).unwrap_or(0);
        (line, ((height - self.rows[line].top) / (self.rows[line].tall + GAP)).clamp(0.0, 1.0))
    }

    /// The other way round.
    fn moved(&self, (line, part): (usize, f32)) -> f32 {
        self.rows[line].top + part * (self.rows[line].tall + GAP) + self.eye()
    }

    /// The page follows the song, or the hand of the listener.
    fn follow(&self, app: &App, song: Uri, current: usize, glide: Option<Glide>, wheel: f32, time: f64) -> Glide {
        let known = glide.filter(|glide| glide.song == song && glide.from.len() == self.rows.len() + 1);
        let mut glide = known.unwrap_or_else(|| Glide {
            song,
            index: current,
            from: vec![(self.rest(current), 0.0); self.rows.len() + 1].into(),
            to: self.rest(current),
            at: 0.0,
            is_up: true,
            lag: 0.0,
            hand: 0.0,
            hand_at: -HAND,
            read: self.read(self.rest(current)),
            is_held: false,
        });
        let grown = self.rest(glide.index) - glide.to;
        if grown != 0.0 {
            // Whatever opens or closes on the way, the rest of it stays as long as it was.
            glide.from = glide.from.iter().map(|(place, speed)| (place + grown, *speed)).collect();
        }
        let place = |glide: &Glide, line: usize| {
            let to = self.rest(glide.index);
            if app.reduced { (to, 0.0) } else { glide.place(line, to, time) }
        };
        if !self.synced || glide.hand != 0.0 {
            // Whatever grows or shrinks above it, the line that is being read stays where it is.
            glide.hand = self.moved(glide.read) - place(&glide, glide.index).0;
        }
        if wheel != 0.0 {
            glide.hand_at = time;
        }
        // In a pause there is no song to follow, unless the listener goes to another place in it.
        let waits = !app.playing && glide.hand != 0.0 && glide.index == current;
        let is_in_hand = (app.playing || glide.index == current) && time - glide.hand_at < HAND;
        glide.is_held = !self.synced || app.quote.is_some() || waits || is_in_hand;
        if glide.index != current || !glide.is_held && glide.hand != 0.0 {
            let (here, there) = (place(&glide, current).0, self.rest(current));
            let all = (0..glide.from.len()).map(|line| place(&glide, line));
            (glide.from, glide.hand) = if glide.is_held {
                // Nothing moves away from under the pointer.
                (all.map(|(place, _)| (place - here + there, 0.0)).collect(), glide.hand + here - there)
            } else {
                (all.map(|(place, speed)| (place + glide.hand, speed)).collect(), 0.0)
            };
            // One line after the other sets off, but none of them stops on its way for that.
            glide.lag = LATER * (2.0 * (time - glide.at - 1.0)).clamp(0.0, 1.0);
            glide.is_up = there >= glide.from[current].0;
            (glide.index, glide.at) = (current, time);
        }
        let (least, rest) = (if self.synced { 0.0 } else { self.eye() }, self.rest(current));
        let hand = glide.hand - wheel;
        glide.hand = hand.clamp((least - rest).min(0.0), (self.tall - rest).max(0.0));
        glide.read = self.read(place(&glide, current).0 + glide.hand);
        glide.to = self.rest(current);
        glide
    }
}

/// All lines, with the one that is sung always at the same height.
fn lines(app: &App, ui: &mut Ui, space: &Space, track: &Track, lyrics: &Lyrics, time: f64, out: &mut Actions) {
    let Space { body, page, taken } = *space;
    let id = Id::unique("lyrics");
    // They make room for messages at the bottom, too.
    let covered = [0.0, 84.0, 134.0][messages(app).min(2)];
    let time_to_move = if app.reduced { 0.0 } else { 0.15 };
    let floor = body.bottom() - ui.ctx().animate_value_with_time(id.with("covered"), covered, time_to_move);
    let sheet = Sheet::new(app, ui, space, floor - body.top(), track, lyrics);

    let now = app.position().as_secs_f32() * 1000.0;
    let sung_last = || lyrics.lines.iter().rposition(|line| line.at as f32 <= now + AHEAD);
    let current = if lyrics.synced { sung_last().unwrap_or(0) } else { 0 };
    if app.playing
        && lyrics.synced
        && let Some(next) = lyrics.lines.get(current + 1)
    {
        // In time for the next line, even if nothing else moves until then.
        let wait = (next.at as f32 - AHEAD - now).max(0.0) as u64 + 1;
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(wait));
    }
    let is_over = ui.rect_contains_pointer(body) && !app.dj.swoosh.is_open();
    let wheel = if is_over { ui.input(|input| input.smooth_scroll_delta.y) } else { 0.0 };
    // Those without times do not move by themselves, and cannot be reached one by one.
    let wheel = if lyrics.synced { wheel } else { wheel + leafed(app, ui, body) };
    let before = ui.data(|data| data.get_temp::<Glide>(id));
    let glide = sheet.follow(app, track.uri, current, before, wheel, time);
    ui.data_mut(|data| data.insert_temp(id, glide.clone()));
    if !app.reduced && time - glide.at < GLIDE + 10.0 * glide.lag {
        ui.ctx().request_repaint();
    }
    let to = sheet.rest(current);
    let place = |line: usize| glide.hand + if app.reduced { to } else { glide.place(line, to, time).0 };

    let left = body.left() + 24.0;
    let wide = body.width() - 64.0;
    let breeze = if app.reduced { 0.0 } else { anim::clock(ui, id.with("leaves"), 1.0) };
    let reading = ui.ctx().animate_bool_responsive(id.with("reading"), glide.is_held && lyrics.synced);
    for (i, row) in sheet.rows.iter().enumerate() {
        let y = body.top() + sheet.focus + row.top + row.tall / 2.0 - place(i);
        if y + row.tall < body.top() || y - row.tall > body.bottom() {
            continue;
        }
        let now_sung = lyrics.synced && i == current;
        let swell = if app.reduced { 0.0 } else { 0.45 };
        let lit = ease_out(ui.ctx().animate_bool_with_time(id.with((track.uri, i)), now_sung, swell));
        let scale = SMALL + (1.0 - SMALL) * lit;
        let middle = pos2(left, y);
        // They fade at the edges, and before they would get behind the buttons.
        let half = row.tall * scale / 2.0;
        let above = ((y - half - body.top()) / 40.0 + 0.6).clamp(0.0, 1.0);
        let below = ((floor - y - half) / 70.0 + 0.35).clamp(0.0, 1.0);
        let free = taken.map_or(1.0, |taken| (row.distance(middle, scale, taken) / 16.0).min(1.0));
        let edge = above.max(lit).min(free) * below.max(lit);
        if edge < 0.01 {
            continue;
        }
        let area = Rect::from_min_size(pos2(left - 14.0, y - row.tall / 2.0 - 7.0), vec2(wide + 28.0, row.tall + 14.0));
        // Lines on top of each other while gliding must not share a name.
        let ui = &mut ui.new_child(UiBuilder::new().max_rect(area).id_salt(("line", i)));
        let near = press_line(app, ui, area, lyrics, i, track, out);
        let far = (i as f32 - current as f32).abs();
        let quiet = if lyrics.synced { (0.46 - 0.035 * far).max(0.24) } else { 0.90 };
        let quiet = quiet + (0.70 - quiet).max(0.0) * reading.max(near);
        // Lines farther away are out of focus, until the listener looks at them.
        let sharp = reading.max(near).max(lit);
        let blur = if lyrics.synced { far.min(5.0) * 0.55 * (1.0 - sharp) } else { 0.0 };
        let Some(words) = row.texts.first() else {
            leaves(ui, middle, part_of(lyrics, i, now), lit, quiet * edge, breeze);
            continue;
        };
        if lit > 0.01 {
            let light = Color32::WHITE.gamma_multiply(0.07 * lit * edge);
            let size = words.galley.size().x * scale;
            // On the whole page, or it would end in a straight edge beside the lines.
            let mut p = ui.painter().clone();
            p.set_clip_rect(page);
            anim::glow(&p, middle + vec2(size * 0.45, 0.0), size * 0.62 + 60.0, light);
        }
        let runs = now_sung && app.playing && !app.reduced;
        let run = if runs { sweep(lyrics, i, now, &words.galley) } else { 1.0 };
        for (text, at, scale) in row.places(middle, scale) {
            let shown = edge * text.grown;
            let strength = [quiet * shown * text.strength[0], lit * shown * text.strength[1]];
            sung(ui, &text.galley, at, scale, strength, blur, if text.is_sung { run } else { 1.0 });
        }
    }
    if !lyrics.by.is_empty() {
        // The last line of all, which moves like the others.
        let y = body.top() + sheet.focus + sheet.tall + 12.0 - place(sheet.rows.len());
        let shown = ((floor - y - 8.0) / 40.0 + 0.35).clamp(0.0, 1.0);
        let text = format!("Lyrics provided by {}", lyrics.by);
        let color = Color32::from_white_alpha(150).gamma_multiply(shown);
        line(ui.painter(), pos2(left, y), Align2::LEFT_CENTER, &text, regular(12.5), color, wide);
    }
}

/// Jumps to a line, or chooses it for sharing. Returns how much it is pointed at.
fn press_line(app: &App, ui: &Ui, place: Rect, lyrics: &Lyrics, index: usize, track: &Track, out: &mut Actions) -> f32 {
    let one = &lyrics.lines[index];
    let chosen = app.quote.is_some_and(|(from, to)| (from..to).contains(&index));
    let mark = ui.ctx().animate_bool_responsive(ui.scope_id().with("chosen"), chosen);
    ui.painter().rect_filled(place, 12.0, Color32::WHITE.gamma_multiply(0.16 * mark));
    if !lyrics.synced && app.quote.is_none() || app.quote.is_some() && one.text.is_empty() {
        return 0.0;
    }
    let response = ui.interact(place, ui.scope_id().with("press"), Sense::click());
    let label = if one.text.is_empty() { "Music without words" } else { &*one.text };
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    if response.has_focus() {
        ui.painter().rect_stroke(place, 12.0, Stroke::new(2.0, t::COPPER), StrokeKind::Inside);
    }
    let near = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        match app.quote {
            Some(quote) => out.push(Action::Quote(Some(choose(quote, index)))),
            None if track.length.0 > 0 => out.push(Action::Seek(one.at as f32 / track.length.0 as f32)),
            None => {}
        }
    }
    near
}

/// Light runs through a line when its turn comes. Spotify only says when a line starts,
/// so this is quick and does not pretend to know the single words.
fn sweep(lyrics: &Lyrics, index: usize, now: f32, words: &Galley) -> f32 {
    let start = lyrics.lines[index].at as f32 - AHEAD;
    let end = lyrics.lines.get(index + 1).map_or(start + 4000.0, |next| next.at as f32);
    let rows = words.rows.len() as f32;
    let time = ((end - start) * 0.45).clamp(250.0, 700.0 + 350.0 * rows);
    ((now - start) / time).clamp(0.0, 1.0)
}

/// `quiet` is the strength of a line that waits, and `lit` how much of a current one it is.
fn sung(ui: &Ui, words: &Arc<Galley>, anchor: Pos2, scale: f32, [quiet, lit]: [f32; 2], blur: f32, part: f32) {
    let corner = anchor - vec2(0.0, words.size().y / 2.0);
    let turn = TSTransform::new(anchor.to_vec2() * (1.0 - scale), scale);
    let text = |strength: f32| {
        let mut shape = TextShape::new(corner, words.clone(), Color32::WHITE).with_opacity_factor(strength);
        if scale < 0.999 {
            shape.transform(turn);
        }
        shape
    };
    if blur > 0.25 {
        // Many faint copies around the same place look like one that is out of focus.
        const COPIES: usize = 10;
        let faint = text(1.0 - (1.0 - quiet.min(0.95)).powf(1.0 / COPIES as f32));
        for i in 0..COPIES {
            let angle = i as f32 * 2.4;
            let mut copy = faint.clone();
            copy.pos += vec2(angle.cos(), angle.sin()) * blur * ((i as f32 + 0.5) / COPIES as f32).sqrt() * 1.4;
            ui.painter().add(copy);
        }
        return;
    }
    if part >= 1.0 || lit < 0.01 {
        ui.painter().add(text(quiet + (1.0 - quiet).max(0.0) * lit));
        return;
    }
    ui.ctx().request_repaint();
    ui.painter().add(text(quiet));
    // A soft edge, made of a few steps on top of each other.
    const STEPS: usize = 8;
    const SOFT: f32 = 130.0;
    let total: f32 = words.rows.iter().map(|row| row.rect().width() + SOFT).sum();
    let mut left = part * total;
    for row in &words.rows {
        let place = row.rect().translate(corner.to_vec2());
        for step in 0..STEPS {
            let reach = (left - SOFT * step as f32 / STEPS as f32).clamp(0.0, place.width());
            if reach > 0.0 {
                let shown = Rect::from_min_size(place.min, vec2(reach, place.height()));
                let shown = Rect::from_min_max(turn * shown.min, turn * shown.max);
                ui.painter().with_clip_rect(shown.intersect(ui.clip_rect())).add(text(lit * 0.24));
            }
        }
        left -= place.width() + SOFT;
    }
}

/// While nobody sings, three leaves grow until the next line.
fn leaves(ui: &Ui, anchor: Pos2, part: f32, lit: f32, quiet: f32, time: f64) {
    for (i, (_, _, angle, ..)) in t::MARK.into_iter().enumerate() {
        let grown = (part * 3.0 - i as f32).clamp(0.0, 1.0);
        let sway = (time * 2.2 + i as f64 * 1.3).sin() as f32;
        let size = 14.0 + lit * (8.0 + 22.0 * ease_out(grown) + 1.5 * sway);
        let at = anchor + vec2(16.0 + 34.0 * i as f32, 2.0 * sway * lit);
        let strength = quiet + (1.0 - quiet) * lit * (0.35 + 0.65 * grown);
        t::leaf(ui.painter(), at, size, angle + 0.10 * sway * lit, [Color32::WHITE; 2], strength);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_is_a_few_lines_in_a_row() {
        assert_eq!(choose((0, 0), 7), (7, 8));
        assert_eq!(choose((7, 8), 9), (7, 10), "the line between comes along");
        assert_eq!(choose((7, 10), 5), (5, 10));
        assert_eq!(choose((5, 10), 10), (10, 11), "a sixth line starts over");
        assert_eq!(choose((5, 10), 9), (5, 9));
        assert_eq!(choose((5, 10), 5), (6, 10));
        assert_eq!(choose((5, 6), 5), (5, 5), "nothing is chosen any more");
    }

    /// Words in every kind of letters, with those that reach far up and far down.
    const WORDS: [&str; 7] = [
        "Gypsy jazz, quietly (yes) \u{c5}\u{c9}\u{d1}\u{d6}",
        "ゆっくり 帰ろう 夜の窓に灯りがひとつ 鬱",
        "천천히 집으로 가자 빛 뷁",
        "慢慢回家 窗裡一盞燈 灣",
        "Щёлкай, Йод! Унеси меня домой Ґ",
        "Πάρε με σπίτι αργά, Ϋ ψ",
        "Đưa tôi về nhà, Ệ Ỗ Ậ gậy",
    ];

    /// The top and bottom of the letters in a text, not of the room around them.
    fn ink((text, at, scale): (&Text, Pos2, f32)) -> (f32, f32) {
        let corner = at.y - text.galley.size().y * scale / 2.0;
        let ink = text.galley.mesh_bounds;
        (corner + ink.top() * scale, corner + ink.bottom() * scale)
    }

    fn check(rows: &[Vec<Arc<Galley>>], scale: f32, [open, apart]: [f32; 2]) {
        let mut last = f32::NEG_INFINITY;
        let mut top = 0.0;
        for galleys in rows {
            let texts = galleys.iter().zip([(0.0, 1.0), (5.0, open), (7.0, apart)]);
            let texts = texts.map(|(galley, (gap, grown))| Text {
                galley: galley.clone(),
                gap,
                grown,
                strength: [1.0; 2],
                is_sung: true,
            });
            let row = Row::new(texts.collect(), top);
            let middle = pos2(0.0, top + row.tall / 2.0);
            for place in row.places(middle, scale) {
                let (from, to) = ink(place);
                assert!(from > last - 0.01, "{:?} touches what is above it", place.0.galley.job.text);
                assert!(to >= from);
                last = to;
            }
            top += row.tall + GAP;
        }
    }

    #[test]
    fn the_texts_of_a_line_never_touch() {
        let ctx = egui::Context::default();
        t::install(&ctx);
        let meanings = languages::choices("").map(|language| format!("{}, {} (gjpqy)", language.own, language.name));
        let meanings: Vec<String> = meanings.collect();
        let sounds = ["yukkuri kaerou, gjpqy", "\u{100}\u{1cd} m\u{e0}nm\u{e0}n hu\u{ed}ji\u{101}, \u{1e24}gjpqy"];
        // The fonts for other letters arrive one after the other.
        for last in [false, false, true] {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                for (size, wide) in [(24.0, 260.0), (36.0, 420.0), (58.0, 1100.0)] {
                    let lay = |text: &str, font: FontId| ui.painter().layout(text.into(), font, Color32::WHITE, wide);
                    let row = |i: usize| {
                        let sound = lay(sounds[i % 2], heavy(size * 0.52));
                        let meaning = lay(&meanings[i], bold((size * 0.5_f32).max(14.0)));
                        vec![lay(WORDS[i % WORDS.len()], heavy(size)), sound, meaning]
                    };
                    let rows: Vec<_> = (0..meanings.len()).map(row).collect();
                    let states = (0..=10).flat_map(|open| (0..=10).map(move |apart| [open, apart]));
                    for state in states.filter(|_| last) {
                        for scale in [SMALL, 0.9, 1.0] {
                            check(&rows, scale, state.map(|part| part as f32 / 10.0));
                        }
                    }
                }
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn lines_know_how_far_the_buttons_are() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = ui.painter().layout("A line".into(), regular(20.0), Color32::WHITE, 500.0);
            let size = galley.size();
            let text = Text { galley, gap: 0.0, grown: 1.0, strength: [1.0; 2], is_sung: true };
            let row = Row::new(vec![text], 0.0);
            let beside = |x: f32, y: f32| {
                let corner = pos2(size.x + x, size.y / 2.0 + y);
                row.distance(Pos2::ZERO, 1.0, Rect::from_min_size(corner, vec2(50.0, 50.0)))
            };
            assert!((beside(30.0, 40.0) - 50.0).abs() < 1.5, "{}", beside(30.0, 40.0));
            assert!((beside(-10.0, 12.0) - 12.0).abs() < 1.5);
            assert_eq!(beside(-10.0, -10.0), 0.0);
        });
        output.textures_delta.clear();
    }
}
