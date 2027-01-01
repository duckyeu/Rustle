//! Lyrics in another language.

use eframe::egui::{Rect, Shape, Vec2};

use super::*;
use crate::app::{Meaning, Words};

/// Opens the lyrics of a song of the demo, and lets it play from `seconds` on.
fn sing(window: &mut Harness<'static, Rustle>, song: usize, seconds: f32) {
    let app = &mut window.state_mut().app;
    app.settings.lyrics = true;
    app.act(Action::PlayPage(Source::Liked, Some(song)), 0.0, 0.8);
    if *app.view() != View::Lyrics {
        app.act(Action::Open(View::Lyrics), 0.0, 0.8);
    }
    window.run_steps(6);
    let uri = crate::demo::track(song).uri;
    until(window, "the song plays", |app| app.queue.current().is_some_and(|track| track.uri == uri) && app.playing);
    let part = seconds / window.state().app.length().as_secs_f32();
    window.state_mut().app.act(Action::Seek(part), 0.0, 0.8);
    window.run_steps(10);
}

/// Chooses an entry of the languages, which may have to be scrolled to.
fn choose(window: &mut Harness<'static, Rustle>, language: &str) {
    window.get_by_label("Translate").click();
    window.run_steps(12);
    window.get_by_label(language).scroll_to_me();
    window.run_steps(40);
    let place = window.get_by_label(language).rect();
    click_with(window, place.center(), PointerButton::Primary);
    window.run_steps(4);
}

fn is_here(window: &Harness<'static, Rustle>, language: &str) -> bool {
    matches!(window.state().app.meaning(), Meaning::Here(translation) if &*translation.language == language)
}

#[test]
fn lyrics_are_translated_to_the_chosen_language() {
    let mut window = window();
    window.run_steps(4);
    sing(&mut window, 3, 10.0);
    settled(&mut window, "words-spanish");
    window.get_by_label("Translate").click();
    window.run_steps(20);
    settled(&mut window, "words-languages");
    window.get_by_label("English").click();
    film(&mut window, "words-move-apart", 4, 4);
    assert!(is_here(&window, "en"));
    assert_eq!(window.state().app.settings.translate.as_deref(), Some("en"));
    settled(&mut window, "words-english");

    choose(&mut window, "German");
    assert!(is_here(&window, "de"));
    settled(&mut window, "words-german");

    // Not every language is there, which the page explains for a moment.
    choose(&mut window, "Swedish");
    assert_eq!(window.state().app.meaning(), Meaning::Missing);
    let said = |window: &Harness<'static, Rustle>| window.state().app.said.as_ref().unwrap().0.to_string();
    assert_eq!(said(&window), "Spotify has no Swedish translation of this song");
    window.run_steps(20);
    settled(&mut window, "words-no-swedish");
    choose(&mut window, "Spanish");
    assert_eq!(window.state().app.meaning(), Meaning::Same);
    assert_eq!(said(&window), "This song is in Spanish already");
    window.run_steps(20);
    settled(&mut window, "words-same");

    window.get_by_label("Translate").click();
    window.run_steps(12);
    window.get_by_label("Do not translate").click();
    window.run_steps(6);
    assert_eq!(window.state().app.meaning(), Meaning::Off);
    assert_eq!(window.state().app.settings.translate, None);
    settled(&mut window, "words-as-they-are");
}

#[test]
fn the_next_song_is_translated_by_itself() {
    let mut window = window();
    window.run_steps(4);
    window.state_mut().app.act(Action::Translate(Some("en".into())), 0.0, 0.8);
    sing(&mut window, 3, 10.0);
    assert!(is_here(&window, "en"));
    sing(&mut window, 1, 10.0);
    assert_eq!(window.state().app.meaning(), Meaning::Same, "that one is English");
    settled(&mut window, "words-already-english");
    sing(&mut window, 4, 10.0);
    assert!(is_here(&window, "en"));

    // How it sounds and what it means, at the same time.
    until(&mut window, "Windows has rewritten the lines", |app| app.latin.is_some());
    window.run_steps(3);
    window.get_by_label("Romanize").click();
    window.run_steps(30);
    settled(&mut window, "words-japanese");
    window.state_mut().app.act(Action::Immerse(true), 0.0, 0.8);
    settled(&mut window, "words-full-screen");
}

#[test]
fn a_translation_that_does_not_come_is_explained() {
    let mut window = window();
    window.run_steps(4);
    sing(&mut window, 3, 10.0);
    let song = crate::demo::track(3).uri;
    choose(&mut window, "French");
    let refused = News::Lyrics(song, Some("fr".into()), Err("Spotify did not answer in time.".into()));
    window.state().app.post().send(Msg::News(refused));
    window.run_steps(30);
    assert!(matches!(window.state().app.meaning(), Meaning::Failed(_)));
    let said = window.state().app.said.as_ref().unwrap().0.clone();
    assert_eq!(&*said, "The translation did not arrive. Spotify did not answer in time.");
    settled(&mut window, "words-trouble");
    // The words themselves stay, and choosing it again is another try.
    choose(&mut window, "French");
    assert_eq!(window.state().app.meaning(), Meaning::Missing);
}

#[test]
fn translations_fit_small_windows_and_stay_still() {
    let mut window = window();
    window.set_size(vec2(860.0, 560.0));
    window.state_mut().app.act(Action::Animations(false), 0.0, 0.8);
    window.state_mut().app.act(Action::Translate(Some("en".into())), 0.0, 0.8);
    window.run_steps(4);
    sing(&mut window, 4, 10.0);
    until(&mut window, "Windows has rewritten the lines", |app| app.latin.is_some());
    window.state_mut().app.act(Action::Romanize(true), 0.0, 0.8);
    settled(&mut window, "words-small");
    window.get_by_label("Translate").click();
    window.run_steps(10);
    settled(&mut window, "words-small-languages");
}

/// The words of a song in the order in which they have to be on screen: each line, how it
/// sounds, and what it means.
fn expected(window: &Harness<'static, Rustle>) -> Vec<String> {
    let app = &window.state().app;
    let Some((song, Words::Here(lyrics))) = &app.words else { panic!("no lyrics") };
    let latin = app.latin.as_ref().filter(|(rewritten, _)| rewritten == song).map(|(_, lines)| lines.clone());
    let meaning = app.translating.language.as_deref().and_then(|language| lyrics.translation(language));
    let mut all = Vec::new();
    for (i, line) in lyrics.lines.iter().enumerate().filter(|(_, line)| !line.text.is_empty()) {
        all.push(line.text.to_string());
        all.extend(latin.as_ref().and_then(|lines| lines[i].clone()));
        all.extend(meaning.map(|meaning| meaning.lines[i].to_string()).filter(|text| !text.is_empty()));
    }
    all.push(format!("Lyrics provided by {}", lyrics.by));
    all
}

/// A text on screen: where its letters are, the part of that which is not cut off, and how
/// strong it is.
struct Seen {
    text: String,
    whole: Rect,
    place: Rect,
    /// The same for each of its rows.
    rows: Vec<Rect>,
    strength: f32,
}

/// Every text of the lyrics that can be seen, from top to bottom. The copies that make a text
/// look out of focus belong together.
fn seen(window: &Harness<'static, Rustle>, wanted: &[String]) -> Vec<Seen> {
    fn collect(shape: &Shape, clip: Rect, wanted: &[String], all: &mut Vec<Seen>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, clip, wanted, all)),
            Shape::Text(text) => {
                let (words, whole) = (&text.galley.job.text, text.visual_bounding_rect());
                let place = whole.intersect(clip);
                if !place.is_positive() || !wanted.contains(words) {
                    return;
                }
                let strength = text.opacity_factor;
                let row = |row: &eframe::egui::epaint::text::PlacedRow| {
                    let letters = row.row.visuals.mesh_bounds.translate(row.pos.to_vec2() + text.pos.to_vec2());
                    letters.intersect(clip)
                };
                let rows: Vec<Rect> = text.galley.rows.iter().map(row).collect();
                let is_copy = |it: &&mut Seen| it.text == *words && it.whole.center().distance(whole.center()) < 9.0;
                match all.iter_mut().find(is_copy) {
                    Some(it) => (it.place, it.strength) = (it.place.union(place), it.strength + strength),
                    None => all.push(Seen { text: words.clone(), whole, place, rows, strength }),
                }
            }
            _ => {}
        }
    }
    let mut all = Vec::new();
    for shape in &window.output().shapes {
        collect(&shape.shape, shape.clip_rect, wanted, &mut all);
    }
    // Fainter than this, nobody can see it.
    all.retain(|it| it.strength > 0.015);
    all.sort_by(|a, b| a.whole.top().total_cmp(&b.whole.top()));
    all
}

/// Lets some time pass and looks at every single picture: nothing may touch anything else,
/// and everything has to be in the right order.
fn watch(window: &mut Harness<'static, Rustle>, what: &str, pictures: usize) -> usize {
    let mut most = 0;
    for picture in 0..pictures {
        window.step();
        let wanted = expected(window);
        let seen = seen(window, &wanted);
        for (i, Seen { text, place, rows, strength, .. }) in seen.iter().enumerate() {
            for Seen { text: other, place: at, .. } in &seen[i + 1..] {
                let shared = place.intersect(*at);
                let touches = shared.width() > 0.5 && shared.height() > 0.5;
                assert!(!touches, "{what}, picture {picture}: {text:?} at {place} and {other:?} at {at}");
            }
            for name in ["Translate", "Romanize", "Share"] {
                let Some(button) = window.query_by_label(name) else { continue };
                let at = button.rect();
                let is_behind = rows.iter().any(|row| row.is_positive() && at.shrink(1.0).intersects(*row));
                let where_ = format!("{text:?} at {place}, {strength}, is behind {name} at {at}");
                assert!(!is_behind, "{what}, picture {picture}: {where_}");
            }
        }
        // The same words can come up more than once, so the place in the song is open.
        let is_next = |from: usize| {
            let mut rest = wanted[from..].iter();
            seen.iter().all(|it| rest.any(|next| *next == it.text))
        };
        let order: Vec<&String> = seen.iter().map(|it| &it.text).collect();
        assert!((0..=wanted.len()).any(is_next), "{what}, picture {picture}: wrong order: {order:#?}");
        most = most.max(seen.len());
    }
    most
}

/// Where a message above the player is, if it is there.
fn message(window: &Harness<'static, Rustle>, wanted: &str) -> Option<Rect> {
    fn find(shape: &Shape, wanted: &str) -> Option<Rect> {
        match shape {
            Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, wanted)),
            Shape::Text(text) if text.galley.job.text == wanted => {
                Some(text.visual_bounding_rect().expand2(vec2(18.0, 12.0)))
            }
            _ => None,
        }
    }
    window.output().shapes.iter().find_map(|shape| find(&shape.shape, wanted))
}

#[test]
fn lines_make_room_for_a_message() {
    for size in [vec2(1280.0, 820.0), vec2(860.0, 560.0)] {
        let mut window = window();
        window.set_size(size);
        window.run_steps(4);
        sing(&mut window, 3, 14.0);
        let (said, notice) = ("Spotify has no Swedish translation of this song", "Something about the sound.");
        let mut messages = vec![said];
        for has_notice in [false, true] {
            if has_notice {
                window.state_mut().app.notice = Some(notice.into());
                messages.push(notice);
            }
            window.state_mut().app.act(Action::Translate(Some("sv".into())), 0.0, 0.8);
            // It slides up in real time.
            for _ in 0..40 {
                window.step();
                let places: Vec<Rect> = messages.iter().filter_map(|text| message(&window, text)).collect();
                assert!(places.len() < 2 || !places[0].shrink(3.0).intersects(places[1]), "messages touch: {places:?}");
                std::thread::sleep(Duration::from_millis(15));
            }
            let wanted = expected(&window);
            for place in messages.iter().map(|text| message(&window, text).expect(text)) {
                for it in seen(&window, &wanted) {
                    let (text, at) = (&it.text, it.place);
                    assert!(!at.intersects(place), "{text:?} at {at} is behind {place}, {}", it.strength);
                }
            }
        }
        shot(&mut window, &format!("words-two-messages-{}", size.x));
    }
}

/// Where the middle of a text is, if it can be seen.
fn height(window: &Harness<'static, Rustle>, text: &str) -> Option<f32> {
    let found = seen(window, &[text.to_owned()]);
    found.first().map(|it| it.whole.center().y)
}

/// How far everything on the page moves from one picture to the next, at most, and how much
/// that changes at most. The second one is large if something jumps, and also if it stops.
fn moves(window: &mut Harness<'static, Rustle>, pictures: usize, places: &mut Places) -> (f32, f32) {
    let (mut fastest, mut roughest) = (0.0_f32, 0.0_f32);
    // What comes up twice cannot be told apart.
    let mut wanted = expected(window);
    let all = wanted.clone();
    wanted.retain(|text| all.iter().filter(|other| *other == text).count() == 1);
    for _ in 0..pictures {
        window.step();
        let mut now = Places::new();
        for it in seen(window, &wanted) {
            let y = it.whole.center().y;
            let speed = places.get(&it.text).map(|(before, _)| y - before);
            if let Some(speed) = speed {
                fastest = fastest.max(speed.abs());
                let before = places[&it.text].1;
                roughest = roughest.max(before.map_or(0.0, |before| (speed - before).abs()));
            }
            now.insert(it.text, (y, speed));
        }
        *places = now;
    }
    (fastest, roughest)
}

/// Where each text was in the last picture, and how fast it moved.
type Places = std::collections::HashMap<String, (f32, Option<f32>)>;

#[test]
fn lines_that_follow_quickly_glide_on() {
    let mut window = window();
    window.run_steps(4);
    window.state_mut().app.act(Action::Translate(Some("de".into())), 0.0, 0.8);
    sing(&mut window, 3, 9.0);
    window.run_steps(90);
    let places = &mut Places::new();
    moves(&mut window, 3, places);
    // One line after the other, long before the page has come to rest.
    for (seconds, pictures) in [(13.5, 18), (18.0, 24), (22.0, 12), (26.5, 30), (22.0, 15), (18.0, 90)] {
        jump(&mut window, seconds);
        let (fastest, roughest) = moves(&mut window, pictures, places);
        assert!(fastest > 1.0, "nothing moves at {seconds}");
        assert!(fastest < 20.0 && roughest < 5.0, "{seconds}: {fastest} px in one picture, then {roughest} more");
    }
}

#[test]
fn a_place_that_is_read_stays_where_it_is() {
    let mut window = window();
    window.run_steps(4);
    sing(&mut window, 3, 14.0);
    window.run_steps(60);
    // In a pause there is no song to follow.
    window.state_mut().app.act(Action::PlayPause, 0.0, 0.8);
    assert!(!window.state().app.playing);
    wheel(&mut window, -240.0);
    window.run_steps(40);
    let line = "Que el viento sabe leer";
    let before = height(&window, line).expect("scrolled into view");
    window.run_steps(300);
    window.hover_at(pos2(700.0, 420.0));
    window.run_steps(60);
    assert!((height(&window, line).unwrap() - before).abs() < 1.0, "the page has run back in a pause");
    // Going to another place in the song shows that place.
    jump(&mut window, 9.0);
    window.run_steps(120);
    let here = height(&window, "Dej\u{e9} la luna encendida en la cocina").expect("the new place");
    assert!(here > 200.0 && here < 420.0, "{here}");
    window.state_mut().app.act(Action::PlayPause, 0.0, 0.8);

    // Without times, whatever opens above the line that is read must not push it away.
    let Some((_, Words::Here(lyrics))) = &mut window.state_mut().app.words else { panic!("no lyrics") };
    lyrics.synced = false;
    window.run_steps(30);
    wheel(&mut window, -260.0);
    window.run_steps(60);
    let wanted = expected(&window);
    let first = seen(&window, &wanted).into_iter().find(|it| it.whole.top() > 66.0).expect("a line at the top");
    window.state_mut().app.act(Action::Translate(Some("de".into())), 0.0, 0.8);
    for _ in 0..40 {
        window.step();
        let y = height(&window, &first.text).expect("still there");
        assert!((y - first.whole.center().y).abs() < 14.0, "{:?} went from {} to {y}", first.text, first.whole);
    }
}

/// It would look like a box around the words.
#[test]
fn the_light_behind_a_line_has_no_edge() {
    let mut window = window();
    window.set_size(vec2(860.0, 560.0));
    window.run_steps(4);
    sing(&mut window, 3, 14.0);
    window.run_steps(60);
    let clips = window.output().shapes.iter().filter_map(|shape| match &shape.shape {
        // Nothing else on this page is a round mesh with a bright middle.
        Shape::Mesh(mesh) if mesh.vertices.len() == 217 && mesh.vertices[0].color.r() > 10 => {
            let center = mesh.vertices[0].pos;
            (center.x > 280.0 && center.y > 132.0 && center.y < 472.0).then_some(shape.clip_rect)
        }
        _ => None,
    });
    let clips: Vec<Rect> = clips.collect();
    assert!(!clips.is_empty() && clips.iter().all(|clip| clip.top() < 100.0 && clip.left() < 299.0), "{clips:?}");
}

#[test]
fn escape_ends_the_choice_of_lines_first() {
    let mut window = window();
    window.run_steps(4);
    sing(&mut window, 3, 14.0);
    window.state_mut().app.act(Action::Quote(Some((0, 0))), 0.0, 0.8);
    window.run_steps(4);
    window.key_press(Key::Escape);
    window.run_steps(4);
    assert!(window.state().app.quote.is_none() && *window.state().app.view() == View::Lyrics);
    window.state_mut().app.act(Action::Quote(Some((1, 2))), 0.0, 0.8);
    window.state_mut().app.act(Action::Open(View::Home), 0.0, 0.8);
    window.run_steps(4);
    assert!(window.state().app.quote.is_none(), "the choice is over when the page is left");
}

#[test]
fn the_song_above_its_words_has_a_menu() {
    for size in [vec2(1280.0, 820.0), vec2(860.0, 560.0)] {
        let mut window = window();
        window.set_size(size);
        window.run_steps(4);
        sing(&mut window, 3, 14.0);
        window.run_steps(30);
        // The page has arrived.
        window.state_mut().app.view_at = Instant::now() - Duration::from_secs(2);
        window.step();
        let at = if size.x > 1000.0 { pos2(460.0, 300.0) } else { pos2(322.0, 94.0) };
        click_with(&mut window, at, PointerButton::Secondary);
        settled(&mut window, &format!("words-song-menu-{}", size.x));
        assert!(window.query_by_label("Add to queue").is_some(), "{size}");
    }
}

fn jump(window: &mut Harness<'static, Rustle>, seconds: f32) {
    let part = seconds / window.state().app.length().as_secs_f32();
    window.state_mut().app.act(Action::Seek(part), 0.0, 0.8);
}

/// Everything that moves the lines, one after the other and at the same time.
fn nothing_touches(size: Vec2, whole_screen: bool, reduced: bool) {
    let mut window = window();
    window.set_size(size);
    window.state_mut().app.reduced = reduced;
    window.run_steps(4);
    for (song, language) in [(4, "en"), (3, "de"), (1, "de")] {
        let act = |window: &mut Harness<'static, Rustle>, action: Action| window.state_mut().app.act(action, 0.0, 0.8);
        act(&mut window, Action::Romanize(false));
        act(&mut window, Action::Translate(None));
        sing(&mut window, song, 9.0);
        act(&mut window, Action::Immerse(whole_screen));
        if song != 3 {
            until(&mut window, "Windows has rewritten the lines", |app| {
                app.latin.as_ref().is_some_and(|(it, _)| *it == crate::demo::track(song).uri)
            });
        }
        watch(&mut window, "at rest", 5);
        act(&mut window, Action::Translate(Some(language.into())));
        watch(&mut window, "the translation opens", 25);
        act(&mut window, Action::Romanize(true));
        watch(&mut window, "the other letters open below the words", 25);
        for seconds in [13.5, 18.0, 22.0, 26.5, 31.0] {
            jump(&mut window, seconds);
            watch(&mut window, "on to the next line", 45);
        }
        for seconds in [22.0, 40.0, 58.0, 61.0, 64.0] {
            jump(&mut window, seconds);
            watch(&mut window, "to the end of the words", 40);
        }
        jump(&mut window, 5.0);
        watch(&mut window, "back to the start", 70);
        jump(&mut window, 26.5);
        watch(&mut window, "a jump ahead", 12);
        jump(&mut window, 9.0);
        watch(&mut window, "back before it has arrived", 60);
        wheel(&mut window, 160.0);
        watch(&mut window, "scrolled by hand", 20);
        act(&mut window, Action::Translate(None));
        act(&mut window, Action::Romanize(false));
        watch(&mut window, "both close", 25);
        act(&mut window, Action::Romanize(true));
        watch(&mut window, "one opens", 4);
        act(&mut window, Action::Translate(Some(language.into())));
        let most = watch(&mut window, "while the other one still opens", 25);
        assert!(most >= 4, "only {most} texts were on screen");
    }
}

/// What opens or closes does not wait until the page has come to rest.
fn nothing_touches_on_the_way(size: Vec2) {
    let mut window = window();
    window.set_size(size);
    window.run_steps(4);
    sing(&mut window, 1, 9.0);
    let act = |window: &mut Harness<'static, Rustle>, action: Action| window.state_mut().app.act(action, 0.0, 0.8);
    let Some((_, Words::Here(lyrics))) = &window.state().app.words else { panic!("no lyrics") };
    // Far down, where all lines together have grown the most.
    let times: Vec<f32> = lyrics.lines.iter().map(|line| line.at as f32 / 1000.0).collect();
    let last = times.len() - 3;
    let german = || Action::Translate(Some("de".into()));
    for (first, second) in [
        (german(), Action::Translate(None)),
        (Action::Translate(None), german()),
        (Action::Immerse(true), Action::Immerse(false)),
    ] {
        for steps in [3, 7, 14] {
            act(&mut window, first.clone());
            jump(&mut window, times[last - 1] + 0.3);
            watch(&mut window, "before", 70);
            jump(&mut window, times[last] + 0.1);
            watch(&mut window, "on its way", steps);
            act(&mut window, second.clone());
            if matches!(second, Action::Immerse(false)) {
                window.set_size(size);
            }
            let line = {
                let Some((_, Words::Here(lyrics))) = &window.state().app.words else { panic!("no lyrics") };
                lyrics.lines[last].text.to_string()
            };
            for _ in 0..50 {
                watch(&mut window, "and it changes", 1);
                let y = height(&window, &line).expect("the line that is sung never leaves the page");
                assert!(y > 60.0 && y < size.y - 110.0, "{line} is at {y} after {steps} steps");
            }
        }
    }
}

#[test]
fn nothing_touches_when_it_changes_on_the_way() {
    nothing_touches_on_the_way(vec2(1280.0, 820.0));
}

#[test]
fn nothing_touches_when_it_changes_on_the_way_in_a_small_window() {
    nothing_touches_on_the_way(vec2(860.0, 560.0));
}

#[test]
fn a_song_without_times_is_read_with_the_keyboard() {
    let mut window = window();
    window.run_steps(4);
    sing(&mut window, 1, 9.0);
    let Some((_, Words::Here(lyrics))) = &mut window.state_mut().app.words else { panic!("no lyrics") };
    lyrics.synced = false;
    window.run_steps(60);
    let wanted = expected(&window);
    let first = |window: &Harness<'static, Rustle>| seen(window, &wanted)[0].text.clone();
    let before = first(&window);
    window.key_press(Key::PageDown);
    window.run_steps(40);
    assert_ne!(first(&window), before);
    window.key_press(Key::PageUp);
    window.run_steps(40);
    assert_eq!(first(&window), before);
}

#[test]
fn nothing_touches_in_a_window() {
    nothing_touches(vec2(1280.0, 820.0), false, false);
}

#[test]
fn nothing_touches_without_animations() {
    nothing_touches(vec2(1280.0, 820.0), false, true);
}

#[test]
fn nothing_touches_in_a_small_window() {
    nothing_touches(vec2(860.0, 560.0), false, false);
}

#[test]
fn nothing_touches_in_a_low_window() {
    nothing_touches(vec2(1180.0, 580.0), false, false);
}

#[test]
fn nothing_touches_on_the_whole_screen() {
    nothing_touches(vec2(1920.0, 1080.0), true, false);
}
