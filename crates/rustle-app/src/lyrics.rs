//! The words to the song that is playing. The current line grows and lights up, and the
//! others glide past one after the other.

use std::sync::Arc;

use eframe::egui::epaint::{TextShape, emath::TSTransform};
use eframe::egui::{
    Align2, Color32, CursorIcon, Galley, Id, Pos2, Rect, Role, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    WidgetInfo, pos2, vec2,
};
use rustle_core::{Track, Uri};
use rustle_spotify::Lyrics;

use crate::anim::{self, arrive, ease_out, spring};
use crate::app::{Action, App, Words};
use crate::theme::{self as t, Icon, bold, heavy, line, regular};
use crate::ui::{Actions, cover, layer, names, press, song_heart, text_button};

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
/// Where the current line is, from the top.
const FOCUS: f32 = 0.36;
/// Seconds until the buttons leave the full screen.
const REST: f32 = 2.5;
/// As many lines as can be shared at once. More would no longer be a quote.
pub const MOST_LINES: usize = 5;

pub fn page(app: &App, ui: &mut Ui, rect: Rect, time: f64, out: &mut Actions) {
    scenery(app, ui, rect, time);
    let Some(track) = app.queue.current() else {
        return note(ui, rect, "Nothing is playing", "Play a song to see its lyrics here.");
    };
    if !app.settings.lyrics {
        return offer(ui, rect, out);
    }
    let roomy = rect.width() >= 760.0 && rect.height() >= 400.0;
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
                    ui.set_clip_rect(body.intersect(ui.clip_rect()));
                    lines(app, ui, body, track, lyrics, time, out);
                }
                buttons(app, ui, rect, track, lyrics, out);
                return;
            }
            Words::Missing => note(ui, body, "No lyrics for this song", "Spotify has none for it."),
            Words::Failed(reason) => {
                note(ui, body, "The lyrics did not arrive", reason);
                let button = Rect::from_center_size(body.center() + vec2(0.0, 62.0), vec2(120.0, 38.0));
                if text_button(ui, button, "Try again", false, 1.0) {
                    out.push(Action::RetryLyrics);
                }
            }
        },
        _ => waiting(ui, body, time),
    }
    full_screen(app, ui, rect, 1.0, out);
}

/// The colors of the cover, flowing behind everything. From song to song they blend.
fn scenery(app: &App, ui: &Ui, rect: Rect, time: f64) {
    let images = app.queue.current().map(|track| &track.album.images[..]).unwrap_or_default();
    let wanted = images.iter().find_map(|image| app.washes.get(&image.url)).unwrap_or(&anim::PLAIN);
    let shown = anim::blend(ui, Id::unique("wash"), wanted, app.reduced);
    let radius = if app.immersed { 0.0 } else { 14.0 };
    anim::flow(ui.painter(), rect, radius, &shown, if app.reduced { 0.0 } else { time * 1.6 });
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
    let wide = rect.width() - if latin { 390.0 } else { 330.0 };
    line(ui.painter(), at - vec2(0.0, 10.0), Align2::LEFT_CENTER, &track.name, bold(16.0), t::TEXT, wide);
    names(ui, "lyrics artist", at + vec2(0.0, 12.0), &track.artists, 13.0, t::SECOND, wide, out);
}

/// A button like a piece of frosted glass.
pub fn glass(ui: &Ui, rect: Rect, label: &str, icon: Option<Icon>, strong: bool, opacity: f32) -> bool {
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
    response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label).clicked()
}

/// On the whole screen, the buttons leave when the pointer rests.
fn buttons(app: &App, ui: &Ui, rect: Rect, track: &Track, lyrics: &Lyrics, out: &mut Actions) {
    let resting =
        app.immersed && app.quote.is_none() && ui.input(|input| input.pointer.time_since_last_movement()) > REST;
    let shown = 1.0 - ui.ctx().animate_bool_responsive(Id::unique("resting"), resting);
    full_screen(app, ui, rect, shown, out);
    let y = rect.top() + 38.0;
    let place =
        |right: f32, wide: f32| Rect::from_min_size(pos2(rect.right() - right - wide, y - 18.0), vec2(wide, 36.0));
    let Some((from, to)) = app.quote else {
        if glass(ui, place(66.0, 36.0), "Share", Some(Icon::Share), false, shown) {
            out.push(Action::Quote(Some((0, 0))));
        }
        let on = app.settings.romanize;
        let has = app.latin.as_ref().is_some_and(|(song, _)| *song == track.uri);
        if has && glass(ui, place(110.0, 100.0), "Romanize", None, on, shown) {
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

fn full_screen(app: &App, ui: &Ui, rect: Rect, shown: f32, out: &mut Actions) {
    let place = Rect::from_center_size(pos2(rect.right() - 40.0, rect.top() + 38.0), Vec2::splat(36.0));
    let (label, icon) =
        if app.immersed { ("Leave full screen (Esc)", Icon::Shrink) } else { ("Full screen (F11)", Icon::Expand) };
    if glass(ui, place, label, Some(icon), false, shown) {
        out.push(Action::Immerse(!app.immersed));
    }
}

fn note(ui: &Ui, rect: Rect, title: &str, about: &str) {
    let (p, at, wide) = (ui.painter(), rect.center(), rect.width() - 60.0);
    line(p, at - vec2(0.0, 14.0), Align2::CENTER_CENTER, title, heavy(26.0), t::TEXT, wide);
    line(p, at + vec2(0.0, 18.0), Align2::CENTER_CENTER, about, regular(14.0), Color32::from_white_alpha(200), wide);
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
        let at = body.min + vec2(24.0, body.height() * 0.28 + 58.0 * i as f32);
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
#[derive(Clone, Copy)]
struct Glide {
    song: Uri,
    index: usize,
    from: f32,
    at: f64,
    /// How far the listener has scrolled away, and when.
    hand: f32,
    hand_at: f64,
}

/// How far the song has come in a line, from 0 to 1.
fn part_of(lyrics: &Lyrics, index: usize, now: f32) -> f32 {
    let start = lyrics.lines[index].at as f32;
    let end = lyrics.lines.get(index + 1).map_or(start + 4000.0, |next| next.at as f32);
    ((now - start) / (end - start).max(1.0)).clamp(0.0, 1.0)
}

fn lines(app: &App, ui: &mut Ui, body: Rect, track: &Track, lyrics: &Lyrics, time: f64, out: &mut Actions) {
    let left = body.left() + 24.0;
    let wide = body.width() - 64.0;
    let font = heavy((body.width() / 15.0).min(body.height() / 14.0).clamp(24.0, 58.0));
    let mut bottom = 0.0;
    let latin = app.latin.as_ref().filter(|(song, _)| *song == track.uri).map(|(_, lines)| lines);
    // The other lines move apart to make room.
    let open = ui.ctx().animate_bool_responsive(Id::unique("romanize"), app.settings.romanize && latin.is_some());
    let under = heavy(font.size * 0.52);
    type Laid = Option<Arc<Galley>>;
    let mut places: Vec<(Laid, Laid, f32, f32)> = Vec::with_capacity(lyrics.lines.len());
    for (i, one) in lyrics.lines.iter().enumerate() {
        let words = (!one.text.is_empty())
            .then(|| ui.painter().layout(one.text.to_string(), font.clone(), Color32::PLACEHOLDER, wide));
        let sound = latin.filter(|_| open > 0.0).and_then(|lines| lines.get(i)?.clone());
        let sound = sound.map(|text| ui.painter().layout(text, under.clone(), Color32::PLACEHOLDER, wide));
        let more = sound.as_ref().map_or(0.0, |sound| (sound.size().y + 2.0) * open);
        let tall = words.as_ref().map_or(INTERLUDE, |words| words.size().y) + more;
        places.push((words, sound, bottom + tall / 2.0, tall));
        bottom += tall + GAP;
    }

    let now = app.position().as_secs_f32() * 1000.0;
    let current = lyrics.lines.iter().rposition(|line| line.at as f32 <= now + AHEAD).unwrap_or(0);
    // Without times the page starts at the top and stays where the listener puts it.
    let center = |index: usize| if lyrics.synced { places[index].2 } else { body.height() * FOCUS - 60.0 };
    let id = Id::unique("lyrics");
    let start = Glide { song: track.uri, index: current, from: center(current), at: 0.0, hand: 0.0, hand_at: -HAND };
    let mut glide = ui.data(|data| data.get_temp::<Glide>(id)).filter(|glide| glide.song == track.uri).unwrap_or(start);
    glide.index = glide.index.min(places.len() - 1);
    let still = app.quote.is_some() || time - glide.hand_at < HAND;
    let part = |glide: &Glide, later: f64| {
        let part = if app.reduced { 1.0 } else { spring((time - glide.at - later) as f32) };
        glide.from + (center(glide.index) - glide.from) * part
    };
    if glide.index != current {
        let here = part(&glide, 0.0);
        glide = Glide { index: current, from: here, at: time, ..glide };
        if still {
            // Nothing moves away from under the pointer.
            glide.hand += here - center(current);
            glide.from = center(current);
        }
    }
    let wheel = ui.input(|input| input.smooth_scroll_delta.y);
    if wheel != 0.0 && ui.rect_contains_pointer(body) && !app.dj.swoosh.is_open() {
        glide.hand -= wheel;
        glide.hand_at = time;
    } else if lyrics.synced && !still && glide.hand != 0.0 {
        let step = ui.input(|input| input.stable_dt).min(0.1);
        glide.hand *= if app.reduced { 0.0 } else { (-6.0 * step).exp() };
        glide.hand = if glide.hand.abs() < 0.5 { 0.0 } else { glide.hand };
        ui.ctx().request_repaint();
    }
    let least = if lyrics.synced { 0.0 } else { center(0) };
    glide.hand = glide.hand.clamp(least - center(current), (bottom - center(current)).max(0.0));
    ui.data_mut(|data| data.insert_temp(id, glide));
    if !app.reduced && time - glide.at < GLIDE + 10.0 * LATER {
        ui.ctx().request_repaint();
    }

    let reading = ui.ctx().animate_bool_responsive(id.with("reading"), still && lyrics.synced);
    for (i, (words, sound, middle, tall)) in places.iter().enumerate() {
        let later = LATER * (i as f64 - current as f64 + 1.0).clamp(0.0, 9.0);
        let y = body.top() + body.height() * FOCUS + middle - part(&glide, later) - glide.hand;
        if y + tall < body.top() || y - tall > body.bottom() {
            continue;
        }
        let edge = ((y - body.top()) / 70.0).clamp(0.0, 1.0) * ((body.bottom() - y) / 110.0).clamp(0.0, 1.0);
        let now_sung = lyrics.synced && i == current;
        let swell = if app.reduced { 0.0 } else { 0.45 };
        let lit = ease_out(ui.ctx().animate_bool_with_time(id.with((track.uri, i)), now_sung, swell));
        let place = Rect::from_min_size(pos2(left - 14.0, y - tall / 2.0 - 7.0), vec2(wide + 28.0, tall + 14.0));
        // Lines on top of each other while gliding must not share a name.
        let ui = &mut ui.new_child(UiBuilder::new().max_rect(place).id_salt(("line", i)));
        let near = press_line(app, ui, place, lyrics, i, track, out);
        let far = (i as f32 - current as f32).abs();
        let quiet = if lyrics.synced { (0.46 - 0.035 * far).max(0.24) } else { 0.90 };
        let quiet = quiet + (0.70 - quiet).max(0.0) * reading.max(near);
        // Lines farther away are out of focus, until the listener looks at them.
        let sharp = reading.max(near).max(lit);
        let blur = if lyrics.synced { far.min(5.0) * 0.55 * (1.0 - sharp) } else { 0.0 };
        let anchor = pos2(left, y);
        match words {
            None => leaves(ui, anchor, part_of(lyrics, i, now), lit, quiet * edge, time),
            Some(words) => {
                let scale = SMALL + (1.0 - SMALL) * lit;
                let part = if now_sung && app.playing && !app.reduced { sweep(lyrics, i, now, words) } else { 1.0 };
                if lit > 0.01 {
                    let light = Color32::WHITE.gamma_multiply(0.07 * lit * edge);
                    let size = words.size().x * scale;
                    anim::glow(ui.painter(), anchor + vec2(size * 0.45, 0.0), size * 0.62 + 60.0, light);
                }
                let Some(sound) = sound else {
                    sung(ui, words, anchor, scale, [quiet * edge, lit * edge], blur, part);
                    continue;
                };
                let top = y - tall / 2.0;
                let first = pos2(left, top + words.size().y / 2.0);
                sung(ui, words, first, scale, [quiet * edge, lit * edge], blur, part);
                let second = pos2(left, y + tall / 2.0 - sound.size().y / 2.0);
                let strength = [quiet * edge * open * 0.85, lit * edge * open * 0.80];
                sung(ui, sound, second, scale, strength, blur, part);
            }
        }
    }
    let y = body.top() + body.height() * FOCUS + bottom + 12.0 - part(&glide, 0.0) - glide.hand;
    if !lyrics.by.is_empty() {
        let text = format!("Lyrics provided by {}", lyrics.by);
        line(
            ui.painter(),
            pos2(left, y),
            Align2::LEFT_CENTER,
            &text,
            regular(12.5),
            Color32::from_white_alpha(150),
            wide,
        );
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
}
