//! Every page fits into every window, and can be used with the keyboard alone.

use std::collections::BTreeSet;
use std::sync::Arc;

use eframe::egui::{Color32, Rect, Shape, epaint::ClippedShape};
use rustle_core::{Kind, Uri};
use rustle_spotify::{Account, Audience, Side};

use super::*;
use crate::app::Words;
use crate::theme as t;

fn uri(kind: Kind, number: usize) -> Uri {
    Uri::new(kind, &format!("1Demo{number:017}")).unwrap()
}

/// Opens a page and lets it arrive at once.
fn open(window: &mut Harness<'static, Rustle>, view: View) {
    window.state_mut().app.act(Action::Open(view), 0.0, 0.8);
    window.state_mut().app.view_at -= Duration::from_secs(2);
    window.run_steps(8);
}

/// Something written on screen.
struct Text {
    /// When it was painted. What comes later lies above it.
    turn: usize,
    words: String,
    place: Rect,
    clip: Rect,
    /// It ends in dots.
    is_short: bool,
    /// How many letters are left of it.
    letters: usize,
}

impl Text {
    /// The part that can be seen.
    fn seen(&self) -> Rect {
        self.place.intersect(self.clip)
    }
}

fn texts(window: &Harness<'static, Rustle>) -> Vec<Text> {
    fn collect(shape: &Shape, turn: usize, clip: Rect, found: &mut Vec<Text>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, turn, clip, found)),
            Shape::Text(text) if !text.galley.text().trim().is_empty() => found.push(Text {
                turn,
                words: text.galley.text().to_owned(),
                place: text.visual_bounding_rect(),
                clip,
                is_short: text.galley.elided,
                letters: text.galley.rows.iter().map(|row| row.glyphs.len()).sum(),
            }),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for (turn, ClippedShape { shape, clip_rect, .. }) in window.output().shapes.iter().enumerate() {
        collect(shape, turn, *clip_rect, &mut found);
    }
    found.retain(|text| text.seen().is_positive());
    found
}

/// What nobody can see through, and when it was painted.
fn grounds(window: &Harness<'static, Rustle>) -> Vec<(usize, Rect)> {
    fn collect(shape: &Shape, turn: usize, clip: Rect, found: &mut Vec<(usize, Rect)>) {
        match shape {
            // A window comes together with its shadow.
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, turn, clip, found)),
            Shape::Rect(rect) if rect.fill.a() > 200 => found.push((turn, rect.rect.intersect(clip))),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for (turn, ClippedShape { shape, clip_rect, .. }) in window.output().shapes.iter().enumerate() {
        collect(shape, turn, *clip_rect, &mut found);
    }
    found
}

fn reads(window: &Harness<'static, Rustle>, words: &str) -> bool {
    texts(window).iter().any(|text| text.words.contains(words))
}

/// Names can be as long as they like, and may end in dots. Nothing that Rustle says may.
fn names(app: &App) -> BTreeSet<String> {
    let tracks = (0..400).map(crate::demo::track);
    let mut names: BTreeSet<String> = tracks
        .flat_map(|track| {
            let artists: Vec<String> = track.artists.iter().map(|artist| artist.name.to_string()).collect();
            let line = track.artist_line();
            let radio = [format!("{} radio", track.name), format!("Like {line}")];
            [track.name.to_string(), track.album.name.to_string(), line].into_iter().chain(artists).chain(radio)
        })
        .collect();
    names.extend(app.playlists.iter().map(|playlist| playlist.name.to_string()));
    if let News::Circle(_, _, Ok(people)) = crate::demo::circle(Some("person6".into()), Side::Followers) {
        names.extend(people.iter().map(|one| one.name.to_string()));
    }
    for number in 0..40 {
        let person = format!("person{number}");
        if let News::Person(_, Ok(person)) = crate::demo::person(&person) {
            names.insert(person.name);
            names.extend(person.playlists.iter().map(|listed| listed.name.to_string()));
        }
    }
    names
}

/// What lies above a text, and hides a part of it.
fn cover<'a>(text: &Text, grounds: &'a [(usize, Rect)]) -> Option<&'a Rect> {
    let seen = text.seen().shrink(1.0);
    let covers =
        |(turn, ground): &&(usize, Rect)| *turn > text.turn && ground.shrink(1.0).intersect(seen).is_positive();
    grounds.iter().find(covers).map(|(_, ground)| ground)
}

/// What is wrong with the words on a page.
fn faults(window: &Harness<'static, Rustle>, names: &BTreeSet<String>) -> Vec<String> {
    judge(&texts(window), &grounds(window), names)
}

/// The same while something lies on the page, for what is not below it.
fn faults_on_top(window: &Harness<'static, Rustle>, names: &BTreeSet<String>) -> Vec<String> {
    let (mut texts, grounds) = (texts(window), grounds(window));
    texts.retain(|text| cover(text, &grounds).is_none());
    judge(&texts, &[], names)
}

fn judge(texts: &[Text], grounds: &[(usize, Rect)], names: &BTreeSet<String>) -> Vec<String> {
    let mut faults = Vec::new();
    for text in texts {
        // Shelves are low, and lead on to the right.
        let is_shelf = text.clip.height() < 320.0;
        let is_cut = text.place.left() < text.clip.left() - 0.5 || text.place.right() > text.clip.right() + 0.5;
        if text.is_short && !names.contains(&text.words) {
            faults.push(format!("ends in dots: {}", text.words));
        } else if text.is_short && text.letters < 6 {
            faults.push(format!("hardly anything left: {}", text.words));
        } else if is_cut && !is_shelf {
            faults.push(format!("cut off: {}", text.words));
        }
        if let Some(ground) = cover(text, grounds) {
            faults.push(format!("below something else: {} at {:?}, {ground:?}", text.words, text.place));
        }
    }
    for (i, one) in texts.iter().enumerate() {
        for other in &texts[i + 1..] {
            let both = one.seen().shrink(1.0).intersect(other.seen().shrink(1.0));
            // Links are drawn once more under the pointer.
            if both.is_positive() && one.words != other.words {
                faults.push(format!("on top of each other: {} / {}", one.words, other.words));
            }
        }
    }
    faults
}

#[test]
fn everything_fits_and_nothing_overlaps() {
    let mut window = window();
    window.run_steps(4);
    let names = names(&window.state().app);
    let item = |kind, number| View::Page(Source::Item(uri(kind, number)));
    let lists = window.state().app.playlists.iter().take(3).map(|list| View::Page(Source::Item(list.uri)));
    let person = |name: &str| Some(Arc::from(name));
    let views: Vec<View> = [
        View::Home,
        View::Discover,
        View::Albums,
        View::Stats,
        View::Settings,
        View::Profile,
        View::Page(Source::Liked),
        View::Page(Source::Search("lantern".into())),
        item(Kind::Artist, 0),
        item(Kind::Album, 1),
        View::Page(Source::Songs(uri(Kind::Artist, 0))),
        View::Circle(None, Side::Following),
        View::Circle(None, Side::Followers),
        View::Circle(person("person6"), Side::Followers),
        View::Person("person3".into()),
        View::Person("person10".into()),
        View::Person("nobody".into()),
    ]
    .into_iter()
    .chain(lists)
    .collect();
    window.state_mut().app.act(Action::PlayPage(Source::Liked, Some(3)), 0.0, 0.8);
    until(&mut window, "a song plays", |app| app.playing);
    let mut faults = Vec::new();
    // So high that a whole page can be seen.
    for size in [1280.0, 1164.0, 1000.0, 860.0].map(|wide| vec2(wide, 4000.0)) {
        window.set_size(size);
        for view in &views {
            open(&mut window, view.clone());
            // Everything has to arrive at its place first, in real time.
            std::thread::sleep(Duration::from_millis(40));
            window.run_steps(24);
            let found = self::faults(&window, &names);
            faults.extend(found.into_iter().map(|fault| format!("{} {view:?} {fault}", size.x)));
        }
    }
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
}

/// The name of a state, its page, and how the app gets there.
type State<'a> = (&'a str, View, &'a dyn Fn(&mut App));

/// Goes through states that are rare, each on its page and in every width. `tall` is the
/// height of the window.
fn go_through(states: &[State], tall: f32, look: fn(&Harness<'static, Rustle>, &BTreeSet<String>) -> Vec<String>) {
    let mut faults = Vec::new();
    for (name, view, prepare) in states {
        let mut window = window();
        window.run_steps(4);
        let names = names(&window.state().app);
        window.state_mut().app.act(Action::PlayPage(Source::Liked, Some(3)), 0.0, 0.8);
        until(&mut window, "a song plays", |app| app.playing);
        open(&mut window, view.clone());
        prepare(&mut window.state_mut().app);
        for wide in [1280.0, 1164.0, 860.0] {
            window.set_size(vec2(wide, tall));
            window.run_steps(4);
            std::thread::sleep(Duration::from_millis(40));
            window.run_steps(24);
            settled(&mut window, &format!("rare-{name}-{wide}"));
            faults.extend(look(&window, &names).into_iter().map(|fault| format!("{wide} {name}: {fault}")));
        }
    }
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
}

#[test]
fn an_empty_library_fits() {
    let empty = |app: &mut App| {
        app.playlists.clear();
        app.albums = Some(Ok(Vec::new()));
        app.discoveries = Default::default();
        app.pages.values_mut().for_each(|page| *page = crate::app::Page { complete: true, ..Default::default() });
        app.stats.collection = Default::default();
        app.stats.listening = Default::default();
        app.stats
            .favourites
            .values_mut()
            .for_each(|answer| *answer = Err("Spotify has not counted enough yet.".into()));
    };
    go_through(
        &[
            ("empty-home", View::Home, &empty),
            ("empty-discover", View::Discover, &empty),
            ("empty-albums", View::Albums, &empty),
            ("empty-stats", View::Stats, &empty),
            ("empty-liked", View::Page(Source::Liked), &empty),
            ("empty-search", View::Page(Source::Search("nothing at all".into())), &empty),
        ],
        4000.0,
        faults,
    );
}

#[test]
fn a_library_on_its_way_fits() {
    let coming = |app: &mut App| {
        app.albums = None;
        app.discoveries = Default::default();
        app.pages.values_mut().for_each(|page| *page = Default::default());
        app.stats.favourites.clear();
        (app.profile, app.face.failed) = (None, None);
    };
    go_through(
        &[
            ("coming-home", View::Home, &coming),
            ("coming-discover", View::Discover, &coming),
            ("coming-albums", View::Albums, &coming),
            ("coming-stats", View::Stats, &coming),
            ("coming-profile", View::Profile, &coming),
            ("coming-liked", View::Page(Source::Liked), &coming),
        ],
        4000.0,
        faults,
    );
}

#[test]
fn the_settings_fit_in_every_state() {
    use rustle_core::tuning::{Loudness, Tuning};
    let changed = |app: &mut App| {
        app.quality = "Lossless, 24-bit".into();
        app.act(Action::Lyrics(true), 0.0, 0.8);
        let tuning = Tuning { loudness: Loudness::Quiet, crossfade: 12, equalizer: true, ..Tuning::default() };
        app.act(Action::Tune(tuning), 0.0, 0.8);
    };
    let shared = |app: &mut App| {
        changed(app);
        app.act(Action::Together(Together::Start), 0.0, 0.8);
    };
    use crate::update::{Progress, Version};
    let version = Version::parse("10.20.30").unwrap();
    let ready = move |app: &mut App| app.update = Progress::Ready(version);
    let loading = move |app: &mut App| app.update = Progress::Loading(version);
    // The longest of them.
    let failed = |app: &mut App| {
        app.update = Progress::Failed("The download was damaged, so it was removed. Rustle tries again later.".into());
    };
    go_through(
        &[
            ("settings-update-ready", View::Settings, &ready),
            ("settings-update-loading", View::Settings, &loading),
            ("settings-update-failed", View::Settings, &failed),
        ],
        4000.0,
        faults,
    );
    go_through(
        &[("settings-changed", View::Settings, &changed), ("settings-shared", View::Settings, &shared)],
        4000.0,
        faults,
    );
}

#[test]
fn the_lyrics_fit_in_every_state() {
    let off = |app: &mut App| app.act(Action::Lyrics(false), 0.0, 0.8);
    let missing = |app: &mut App| {
        app.act(Action::Lyrics(true), 0.0, 0.8);
        app.words = app.queue.current().map(|track| (track.uri, Words::Missing));
    };
    let silent = |app: &mut App| {
        app.act(Action::Lyrics(true), 0.0, 0.8);
        app.queue = Default::default();
    };
    go_through(
        &[
            ("lyrics-off", View::Lyrics, &off),
            ("lyrics-missing", View::Lyrics, &missing),
            ("lyrics-silent", View::Lyrics, &silent),
        ],
        4000.0,
        faults,
    );
}

#[test]
fn everything_on_top_of_a_page_fits() {
    use crate::app::Busy;
    use crate::dialog::Dialog;
    let friends = |app: &mut App| app.act(Action::Friends, 0.0, 0.8);
    let refused = |app: &mut App| {
        friends(app);
        let reason = "Spotify did not let you in. Listening together needs Premium, and there may be no room (403).";
        app.party.failed = Some(reason.into());
    };
    let starting = |app: &mut App| {
        friends(app);
        app.party.busy = Some(Busy::Starting);
    };
    let joining = |app: &mut App| {
        friends(app);
        app.party.busy = Some(Busy::Joining);
    };
    let host = |app: &mut App| {
        friends(app);
        app.act(Action::Together(Together::Start), 0.0, 0.8);
    };
    let leaving = |app: &mut App| {
        host(app);
        app.party.busy = Some(Busy::Leaving);
        app.party.failed = Some("Only the host can remove somebody (403).".into());
    };
    let guest = |app: &mut App| {
        friends(app);
        app.act(Action::Together(Together::Join("https://open.spotify.com/socialsession/demo".into())), 0.0, 0.8);
    };
    const LONG: &str = "Songs for the long drive home through the hills when it rains and nobody else is awake";
    let create = |app: &mut App| app.dialog = Some(Dialog::create(vec![]));
    let rename = |app: &mut App| {
        app.dialog = Some(Dialog::Rename { playlist: app.playlists[0].uri, name: LONG.into() });
    };
    let twice = |app: &mut App| {
        let song = app.queue.current().unwrap().uri;
        app.dialog = Some(Dialog::Twice { playlist: app.playlists[0].uri, name: LONG.into(), songs: vec![song] });
    };
    let chooser = |app: &mut App| app.act(Action::ChooseFace, 0.0, 0.8);
    let unreadable = |app: &mut App| {
        chooser(app);
        app.chooser.as_mut().unwrap().fail("Rustle cannot read this file. JPEG and PNG always work.");
    };
    go_through(
        &[
            ("top-friends", View::Home, &friends),
            ("top-refused", View::Home, &refused),
            ("top-starting", View::Home, &starting),
            ("top-joining", View::Home, &joining),
            ("top-host", View::Home, &host),
            ("top-leaving", View::Home, &leaving),
            ("top-guest", View::Home, &guest),
            ("top-create", View::Home, &create),
            ("top-rename", View::Home, &rename),
            ("top-twice", View::Home, &twice),
            ("top-chooser", View::Profile, &chooser),
            ("top-unreadable", View::Profile, &unreadable),
        ],
        700.0,
        faults_on_top,
    );
}

/// Where the keyboard is.
fn focused(window: &Harness<'static, Rustle>) -> Option<Rect> {
    let id = window.ctx.memory(|memory| memory.focused())?;
    window.ctx.read_response(id).map(|response| response.rect)
}

#[test]
fn in_a_narrow_window_the_panel_lies_on_the_page() {
    let mut window = window();
    window.set_size(vec2(1000.0, 700.0));
    window.run_steps(20);
    let is_open = |window: &Harness<'static, Rustle>| window.state().app.is_panel_open();
    window.state_mut().app.act(Action::PlayPage(Source::Liked, Some(3)), 0.0, 0.8);
    until(&mut window, "a song plays", |app| app.playing);
    open(&mut window, View::Page(Source::Item(uri(Kind::Artist, 0))));
    assert!(!is_open(&window), "the page needs the room");
    settled(&mut window, "narrow-panel-closed");

    let toggle = |window: &mut Harness<'static, Rustle>| {
        window.get_by_label("Now playing and queue").click();
        window.run_steps(20);
    };
    toggle(&mut window);
    assert!(is_open(&window));
    settled(&mut window, "narrow-panel-open");
    // A heart of the page comes to lie below the heading of the panel. There it cannot be pressed.
    let heading = texts(&window).into_iter().find(|text| text.words == "Next up").expect("the queue").place.center();
    toggle(&mut window);
    let hearts = |window: &Harness<'static, Rustle>| -> Vec<Pos2> {
        let hearts = window.get_all_by(|node| node.label().is_some_and(|label| label.starts_with("Unlike ")));
        hearts.map(|heart| heart.rect().center()).filter(|at| at.y < 560.0 && at.y > 200.0).collect()
    };
    let lowest = *hearts(&window).last().expect("the artist has liked songs");
    wheel(&mut window, lowest.y - heading.y);
    let at = hearts(&window).into_iter().find(|at| (at.y - heading.y).abs() < 8.0).expect("one is at that height");
    toggle(&mut window);
    let liked = |window: &Harness<'static, Rustle>| window.state().app.pages[&Source::Liked].tracks.len();
    let before = (window.state().app.view().clone(), liked(&window));
    click_with(&mut window, pos2(at.x, heading.y), PointerButton::Primary);
    assert_eq!((window.state().app.view().clone(), liked(&window)), before);
    window.key_press(Key::Escape);
    window.run_steps(20);
    assert!(!is_open(&window));
    assert_eq!(*window.state().app.view(), before.0, "Escape closes what is on top, and only that");

    window.get_by_label("Now playing and queue").click();
    window.run_steps(20);
    open(&mut window, View::Albums);
    assert!(!is_open(&window), "whoever opens a page wants to see it");

    // From the lyrics, too.
    window.state_mut().app.act(Action::Lyrics(true), 0.0, 0.8);
    open(&mut window, View::Lyrics);
    window.get_by_label("Now playing and queue").click();
    window.run_steps(20);
    assert!(is_open(&window) && *window.state().app.view() != View::Lyrics);

    // In a wide window it has its own place, and stays open.
    window.set_size(vec2(1280.0, 820.0));
    window.run_steps(20);
    assert!(is_open(&window));
    open(&mut window, View::Page(Source::Item(uri(Kind::Artist, 0))));
    assert!(is_open(&window));
    let follow = window.get_by_label("Follow Quillon Vey").rect();
    assert!(follow.right() < 1280.0 - 300.0, "{follow:?}");
}

#[test]
fn the_keyboard_brings_everything_into_view() {
    let mut window = window();
    window.run_steps(4);
    open(&mut window, View::Circle(Some("person6".into()), Side::Followers));
    let mut seen = BTreeSet::new();
    window.get_all_by_label("Followers list").next().unwrap().focus();
    window.run_steps(4);
    for step in 0..60 {
        window.key_press(Key::Tab);
        window.run_steps(24);
        let place = focused(&window).expect("something has the keyboard");
        let is_in_sight = place.top() > 50.0 && place.bottom() < 736.0;
        assert!(is_in_sight, "after {step} steps the keyboard is at {place:?}, which nobody can see");
        seen.insert(format!("{:.0}", place.top()));
    }
    settled(&mut window, "keyboard-far-down");
    let at = |window: &Harness<'static, Rustle>| {
        texts(window).iter().filter(|text| text.words.ends_with(" 2")).map(|text| text.words.clone()).next()
    };
    assert!(at(&window).is_some(), "it went on to those who were far below");
    // And back up again.
    for step in 0..30 {
        window.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
        window.run_steps(24);
        let place = focused(&window).expect("something has the keyboard");
        assert!(place.top() > 50.0 && place.bottom() < 736.0, "{step} steps back it is at {place:?}");
    }
}

#[test]
fn page_down_turns_a_page_further() {
    let mut window = window();
    window.run_steps(4);
    open(&mut window, View::Page(Source::Liked));
    let first = crate::demo::track(0).name;
    assert!(reads(&window, &first));
    let top = |window: &Harness<'static, Rustle>| {
        let numbers = texts(window).into_iter().filter(|text| text.place.left() > 280.0 && text.place.right() < 360.0);
        numbers.filter_map(|text| text.words.parse::<usize>().ok()).min().unwrap()
    };
    let before = top(&window);
    window.key_press(Key::PageDown);
    window.run_steps(40);
    let after = top(&window);
    assert!(after > before + 5, "{before} {after}");
    window.key_press(Key::PageUp);
    window.run_steps(40);
    assert_eq!(top(&window), before);
}

/// Whether the ring of the keyboard is above everything else at a place.
fn has_ring(window: &Harness<'static, Rustle>, place: Rect) -> bool {
    let (mut ring, mut ground) = (None, None);
    for (i, ClippedShape { shape, .. }) in window.output().shapes.iter().enumerate() {
        let Shape::Rect(rect) = shape else { continue };
        if rect.stroke.color == t::COPPER && rect.stroke.width == 2.0 && rect.rect.expand(4.0).contains_rect(place) {
            ring = Some(i);
        } else if rect.fill != Color32::TRANSPARENT && rect.rect.contains(place.left_center() + vec2(3.0, 0.0)) {
            ground = Some(i);
        }
    }
    ring.is_some_and(|ring| ground.is_none_or(|ground| ring > ground))
}

#[test]
fn a_ring_shows_where_the_keyboard_is() {
    let mut window = window();
    window.run_steps(4);
    open(&mut window, View::Page(Source::Item(uri(Kind::Artist, 0))));
    for label in ["Play all", "All songs", "Follow Quillon Vey", "Share", "Shuffle songs"] {
        let place = window.get_by_label(label).rect();
        assert!(!has_ring(&window, place), "{label}");
        window.get_by_label(label).focus();
        window.run_steps(4);
        assert!(has_ring(&window, place), "{label}");
    }
    settled(&mut window, "keyboard-ring");
    // Whoever takes the mouse again does not need it.
    let [old, new] = ["Shuffle songs", "Play all"].map(|label| window.get_by_label(label).rect());
    click_with(&mut window, new.center(), PointerButton::Primary);
    assert!(!has_ring(&window, old) && !has_ring(&window, new));
}

#[test]
fn a_private_playlist_is_made_with_the_keyboard_alone() {
    let mut window = window();
    window.run_steps(4);
    window.key_press_modifiers(Modifiers::COMMAND, Key::N);
    window.run_steps(6);
    window.event(Event::Text("Only for me".into()));
    // Until it has arrived in the middle of the window.
    window.run_steps(60);
    let tab = |window: &mut Harness<'static, Rustle>, label: &str| {
        window.key_press(Key::Tab);
        window.run_steps(4);
        let place = window.get_by_label(label).rect();
        assert_eq!(focused(window).map(|at| at.center()), Some(place.center()), "{label}");
    };
    tab(&mut window, "Public playlist");
    tab(&mut window, "Private playlist");
    settled(&mut window, "keyboard-new-playlist");
    window.key_press(Key::Space);
    window.run_steps(4);
    tab(&mut window, "Cancel");
    tab(&mut window, "Create");
    window.key_press(Key::Enter);
    window.run_steps(6);
    let app = &window.state().app;
    assert_eq!(&*app.playlists[0].name, "Only for me");
    assert_eq!(app.audience(&app.playlists[0]), Some(Audience::Private));
}

#[test]
fn a_page_says_when_songs_are_missing() {
    let mut window = window();
    window.run_steps(4);
    window.set_size(vec2(1280.0, 4000.0));
    let source = Source::Item(window.state().app.playlists[0].uri);
    open(&mut window, View::Page(source.clone()));
    // The last part did not come.
    let page = window.state_mut().app.pages.get_mut(&source).unwrap();
    page.tracks.truncate(12);
    (page.complete, page.failed) = (false, Some("Spotify did not answer in time.".into()));
    settled(&mut window, "songs-missing");
    assert!(reads(&window, "Some songs are missing. Spotify did not answer in time."));
    assert!(!reads(&window, "so far"), "nothing more is on its way");
    window.get_by_label("Try again").click();
    window.run_steps(6);
    assert!(window.state().app.pages[&source].complete && window.query_by_label("Try again").is_none());

    // The same for the saved albums, and for the statistics of the liked songs.
    window.state_mut().app.albums = Some(Err("Spotify did not answer in time.".into()));
    open(&mut window, View::Albums);
    settled(&mut window, "albums-missing");
    window.get_by_label("Try again").click();
    window.run_steps(6);
    assert!(matches!(&window.state().app.albums, Some(Ok(albums)) if !albums.is_empty()));
    let page = window.state_mut().app.pages.get_mut(&Source::Liked).unwrap();
    (page.complete, page.failed) = (false, Some("Spotify did not answer in time.".into()));
    open(&mut window, View::Stats);
    settled(&mut window, "statistics-missing");
    window.get_by_label("Try again").click();
    window.run_steps(6);
    assert!(window.state().app.pages[&Source::Liked].complete);
}

/// The longest sentences about something that did not work.
const REASONS: [&str; 2] = [
    "Spotify wants fewer requests right now. Try again in a few minutes.",
    "Spotify gave an answer that Rustle does not understand (503).",
];

/// Everything that was asked of Spotify ends with the same answer.
fn fail(app: &mut App, lists: &[Source; 2], reason: &Arc<str>) {
    for (source, left) in [(&lists[0], 12), (&lists[1], 0), (&Source::Liked, 40)] {
        let page = app.pages.get_mut(source).unwrap();
        page.tracks.truncate(left);
        (page.complete, page.failed) = (false, Some(reason.clone()));
    }
    app.albums = Some(Err(reason.clone()));
    (app.profile, app.face.failed) = (None, Some(reason.clone()));
    let song = app.queue.current().unwrap().uri;
    app.words = Some((song, Words::Failed(reason.clone())));
    for news in [
        News::Person("nobody".into(), Err(reason.clone())),
        News::Circle(Some("nobody".into()), Side::Followers, Err(reason.clone())),
        News::Favourites(Span::Weeks, Err(reason.clone())),
    ] {
        app.post().send(Msg::News(news));
    }
}

#[test]
fn a_reason_is_never_cut_off() {
    let mut window = window();
    window.run_steps(4);
    let names = names(&window.state().app);
    let lists = [0, 1].map(|i| Source::Item(window.state().app.playlists[i].uri));
    window.state_mut().app.act(Action::Lyrics(true), 0.0, 0.8);
    for list in &lists {
        open(&mut window, View::Page(list.clone()));
    }
    window.state_mut().app.act(Action::PlayPage(Source::Liked, Some(3)), 0.0, 0.8);
    until(&mut window, "a song plays", |app| app.playing);
    let nobody: Arc<str> = "nobody".into();
    let views = [
        View::Page(lists[0].clone()),
        View::Page(lists[1].clone()),
        View::Albums,
        View::Stats,
        View::Profile,
        View::Person(nobody.clone()),
        View::Circle(Some(nobody), Side::Followers),
        View::Lyrics,
    ];
    let mut faults = Vec::new();
    // At 1048 the lyrics have the least room, because the cover is beside them.
    for size in [1280.0, 1164.0, 1048.0, 860.0].map(|wide| vec2(wide, 4000.0)) {
        window.set_size(size);
        for (view, reason) in views.iter().flat_map(|view| REASONS.map(|reason| (view, Arc::from(reason)))) {
            open(&mut window, view.clone());
            fail(&mut window.state_mut().app, &lists, &reason);
            std::thread::sleep(Duration::from_millis(40));
            window.run_steps(24);
            let mut found = self::faults(&window, &names);
            if !reads(&window, &reason) {
                found.push("does not say why".into());
            }
            faults.extend(found.into_iter().map(|fault| format!("{} {view:?} {fault}", size.x)));
        }
    }
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
}

#[test]
fn the_first_page_and_the_messages_are_never_cut_off() {
    let mut window = window();
    window.run_steps(4);
    let names = names(&window.state().app);
    window.state_mut().app.playlists.clear();
    let mut faults = Vec::new();
    for size in [1280.0, 1164.0, 860.0].map(|wide| vec2(wide, 700.0)) {
        window.set_size(size);
        for reason in REASONS.map(Arc::<str>::from) {
            for account in [
                Account::SignedOut,
                Account::InBrowser,
                Account::Connecting,
                Account::Offline(reason.clone()),
                Account::Failed(reason.clone()),
            ] {
                let app = &mut window.state_mut().app;
                app.account = account.clone();
                // Windows can be long-winded, too.
                app.notice = Some(format!("Spotify's player could not be saved: {reason} {reason}").into());
                app.said = Some((format!("That cannot be played now. {reason}").into(), Instant::now()));
                open(&mut window, View::Home);
                std::thread::sleep(Duration::from_millis(40));
                window.run_steps(24);
                let found = self::faults(&window, &names);
                faults.extend(found.into_iter().map(|fault| format!("{} {account:?} {fault}", size.x)));
            }
        }
    }
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
}

#[test]
fn a_list_of_people_only_says_what_is_known() {
    let mut window = window();
    window.run_steps(4);
    let radio = || Some(Arc::from("person6"));
    open(&mut window, View::Circle(radio(), Side::Followers));
    assert!(reads(&window, "At least 1,000 people follow Old Harbour Radio"));
    open(&mut window, View::Person("person6".into()));
    window.get_by_label("44,043 followers").click();
    window.run_steps(20);
    assert!(reads(&window, "44,043 people follow Old Harbour Radio. These are 1,000 of them."));

    // Whoever hides their lists looks the same as somebody whom nobody follows.
    open(&mut window, View::Circle(Some("person10".into()), Side::Followers));
    let about: Vec<String> = texts(&window).into_iter().map(|text| text.words).collect();
    assert!(
        !about.iter().any(|words| words.contains("follow Silent") || words.starts_with("Nobody follows")),
        "{about:?}"
    );

    // Nothing is on its way after a failure.
    open(&mut window, View::Circle(Some("nobody".into()), Side::Following));
    settled(&mut window, "list-failed");
    assert!(!reads(&window, "One moment ...") && reads(&window, "Spotify does not know this person."));
    window.get_by_label("Try again");
}

/// The windows about playlists say everything, also about one with a very long name.
#[test]
fn a_question_is_never_cut_off() {
    let mut window = window();
    window.run_steps(4);
    let playlist = window.state().app.playlists[0].uri;
    for name in
        ["Rain on tin", "Songs for the long drive home through the hills when it rains and nobody else is awake"]
    {
        window.state_mut().app.dialog = Some(crate::dialog::Dialog::Delete { playlist, name: name.into() });
        window.run_steps(20);
        settled(&mut window, &format!("question-{}", name.len()));
        let all = texts(&window);
        let about = all.iter().find(|text| text.words.contains("disappears from all your devices.")).unwrap();
        assert!(!about.is_short);
        let delete = all.iter().rfind(|text| text.words == "Delete").unwrap();
        assert!(about.place.bottom() + 6.0 < delete.place.top() - 10.0, "{:?} {:?}", about.place, delete.place);
        window.state_mut().app.dialog = None;
        window.run_steps(10);
    }
}
