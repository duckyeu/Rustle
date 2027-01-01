//! Drives the whole interface with invented music, and draws it to pictures on request.

use std::time::{Duration, Instant};

use eframe::egui::{
    Event, Key, Modifiers, PointerButton, Pos2, ViewportCommand, ViewportEvent, ViewportId, pos2, vec2,
};
use eframe::egui_wgpu::{WgpuSetup, wgpu};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use rustle_core::tuning::Quality;
use rustle_spotify::{Change, News, Source, Span, Together};
use rustle_win::SystemEvent;

use crate::Rustle;
use crate::app::{Action, App, Msg, Order, Place, View};
use crate::stats::{Listening, Period, spoken};
use crate::whirl::Show;

mod behind;
mod booth;
mod layout;
mod people;
mod profile;
mod words;

/// Like in the program itself. The default would load every driver there is, only to list
/// the graphics cards, and one of them has crashed doing that for several tests at once.
fn graphics() -> WgpuSetup {
    let mut setup = egui_kittest::wgpu::default_wgpu_setup();
    if let WgpuSetup::CreateNew(setup) = &mut setup {
        setup.instance_descriptor.backends = wgpu::Backends::DX12;
    }
    setup
}

fn window() -> Harness<'static, Rustle> {
    let folder = std::env::temp_dir().join("rustle-tests-without-files");
    let window = Harness::builder().with_step_dt(1.0 / 60.0).with_size(vec2(1280.0, 820.0));
    window.wgpu_setup(graphics()).build_eframe(move |cc| {
        let mut app = App::new(&cc.egui_ctx, folder, true);
        // Tests press buttons at once, while those would still be on their way.
        app.show = Show::Over;
        Rustle { app, minimized: false, shell: None, instance: "Rustle tests", stays_until: None }
    })
}

/// Waits until everything has arrived at its place, which takes real time.
fn settled(window: &mut Harness<'static, Rustle>, name: &str) {
    for _ in 0..3 {
        std::thread::sleep(Duration::from_millis(if std::env::var_os("RUSTLE_SHOTS").is_some() { 500 } else { 1 }));
        window.run_steps(4);
    }
    shot(window, name);
}

/// Saves a picture if `RUSTLE_SHOTS` names a folder.
fn shot(window: &mut Harness<'static, Rustle>, name: &str) {
    if let Some(folder) = std::env::var_os("RUSTLE_SHOTS") {
        window.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}.png"))).unwrap();
    }
}

/// Takes several pictures of something that moves. Real time passes as fast as the simulated
/// one, because some animations follow the one and some the other.
fn film(window: &mut Harness<'static, Rustle>, name: &str, pictures: usize, steps: usize) {
    for i in 1..=pictures {
        for _ in 0..steps {
            let start = Instant::now();
            window.step();
            std::thread::sleep(Duration::from_millis(16).saturating_sub(start.elapsed()));
        }
        shot(window, &format!("{name}-{i}"));
    }
}

fn until(window: &mut Harness<'static, Rustle>, what: &str, done: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !done(&window.state().app) {
        assert!(start.elapsed() < Duration::from_secs(40), "waited too long until {what}");
        std::thread::sleep(Duration::from_millis(10));
        window.step();
    }
}

#[test]
fn browses_plays_and_searches() {
    let mut window = window();
    window.run_steps(4);
    settled(&mut window, "home");
    window.get_all_by_label("Discover").next().unwrap().click();
    window.run_steps(4);
    settled(&mut window, "discover");
    window.get_all_by_label("Rain on tin").next().unwrap().click();
    window.run_steps(12);
    assert!(matches!(window.state().app.view(), View::Page(_)));
    window.get_by_label("Play all").click();
    window.run_steps(3);
    until(&mut window, "a song plays", |app| app.playing);
    window.key_press_modifiers(Modifiers::COMMAND, Key::ArrowRight);
    let first = window.state().app.queue.current().unwrap().uri;
    window.run_steps(2);
    until(&mut window, "the next song plays", |app| app.playing);
    assert_ne!(window.state().app.queue.current().unwrap().uri, first);
    window.run_steps(6);
    settled(&mut window, "playlist");
    window.key_press(Key::Space);
    window.run_steps(3);
    assert!(!window.state().app.playing);
    window.key_press_modifiers(Modifiers::COMMAND, Key::K);
    window.run_steps(2);
    window.event(eframe::egui::Event::Text("lantern".into()));
    window.run_steps(2);
    window.key_press(Key::Enter);
    window.run_steps(6);
    assert!(
        matches!(window.state().app.view(), View::Page(rustle_spotify::Source::Search(words)) if words == "lantern")
    );
    settled(&mut window, "search");
}

/// Shows who came to the group, without waiting ten seconds for it.
fn look(window: &mut Harness<'static, Rustle>) {
    window.state_mut().app.act(Action::Together(Together::Look), 0.0, 0.8);
    window.run_steps(3);
}

#[test]
fn friends_listen_together_and_add_songs() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Rain on tin").next().unwrap().click();
    window.run_steps(6);
    window.get_by_label("Play all").click();
    window.run_steps(3);
    until(&mut window, "a song plays", |app| app.playing);
    window.key_press_modifiers(Modifiers::COMMAND, Key::J);
    window.run_steps(4);
    assert!(window.state().app.party.is_open);
    settled(&mut window, "friends-alone");
    window.get_by_label("Start a group").click();
    window.run_steps(3);
    let first = window.state().app.queue.current().unwrap().uri;
    let next = window.state().app.queue.next().unwrap().uri;
    until(&mut window, "the next song waits for everybody", |app| {
        app.party.waiting.first().is_some_and(|song| song.uri == next)
    });
    (0..3).for_each(|_| look(&mut window));
    assert_eq!(window.state().app.party.group.as_ref().unwrap().members.len(), 4);
    let own = window.state().app.queue.upcoming().len();
    window.state_mut().app.act(Action::Add(crate::demo::track(77)), 0.0, 0.8);
    window.run_steps(3);
    until(&mut window, "a song was added", |app| app.party.waiting.len() == 2);
    window.run_steps(70);
    settled(&mut window, "friends-host");
    assert_eq!(window.state().app.queue.current().unwrap().uri, first, "nothing was interrupted");
    // The added song waits behind the one that was handed over already.
    window.state_mut().app.act(Action::Jump(Place::Shared(1)), 0.0, 0.8);
    until(&mut window, "the added song plays", |app| app.queue.current().unwrap().uri == crate::demo::track(77).uri);
    assert_eq!(window.state().app.queue.upcoming().len(), own - 1, "one of the list was passed over");
    window.state_mut().app.act(Action::Dj, 0.0, 0.8);
    assert!(!window.state().app.dj.swoosh.is_open(), "the DJ would talk over the others");
    window.key_press(Key::Escape);
    window.run_steps(12);
    assert!(!window.state().app.party.is_open);
    settled(&mut window, "friends-closed");
    window.state_mut().app.act(Action::Together(Together::Leave), 0.0, 0.8);
    window.run_steps(3);
    let app = &window.state().app;
    assert!(app.party.group.is_none() && !app.is_shared() && app.playing, "the music goes on");
}

#[test]
fn a_guest_follows_the_music_of_a_friend() {
    let mut window = window();
    window.run_steps(4);
    // Pasting the link where one searches is enough.
    window.key_press_modifiers(Modifiers::COMMAND, Key::K);
    window.run_steps(2);
    window.event(Event::Text("https://open.spotify.com/socialsession/0InventedForTheDemo00".into()));
    window.run_steps(4);
    let app = &window.state().app;
    assert!(app.party.is_open && app.search.is_empty() && *app.view() == View::Home);
    window.get_by_label("Join").click();
    window.run_steps(3);
    until(&mut window, "the music of the friend plays", |app| app.playing && app.queue.current().is_some());
    assert!(window.state().app.is_guest());
    settled(&mut window, "friends-guest");
    let before = window.state().app.queue.current().unwrap().uri;
    window.state_mut().app.act(Action::PlayPage(Source::Liked, Some(5)), 0.0, 0.8);
    until(&mut window, "the song waits for everybody", |app| {
        app.party.waiting.iter().any(|song| song.uri == crate::demo::track(5).uri)
    });
    assert_eq!(window.state().app.queue.current().unwrap().uri, before, "one song does not end another one");
    window.state_mut().app.act(Action::PlayAll(Source::Liked), 0.0, 0.8);
    window.run_steps(3);
    assert_eq!(window.state().app.queue.current().unwrap().uri, before);
    window.state_mut().app.act(Action::Next, 0.0, 0.8);
    until(&mut window, "the group moves on", |app| app.queue.current().unwrap().uri != before);
    window.get_by_label("Leave").click();
    window.run_steps(3);
    assert!(!window.state().app.is_shared());
}

#[test]
fn every_artist_leads_to_their_songs_with_dates_and_plays() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Liked songs").next().unwrap().click();
    window.run_steps(4);
    settled(&mut window, "liked");
    // The second artist of a song, in the smaller text below its title.
    let track = crate::demo::track(1);
    assert_eq!(track.artists.len(), 2);
    window.get_all_by_label(&track.artists[1].name).next().unwrap().click();
    window.run_steps(4);
    let artist = track.artists[1].uri.unwrap();
    assert_eq!(*window.state().app.view(), View::Page(Source::Item(artist)));
    settled(&mut window, "artist");
    window.get_by_label("All songs").click();
    window.run_steps(4);
    let source = Source::Songs(artist);
    for (label, order) in [("Sort by plays", Order::Plays), ("Sort by released", Order::Newest)] {
        window.get_by_label(label).click();
        window.run_steps(4);
        let app = &window.state().app;
        let tracks = &app.pages[&source].tracks;
        assert!(tracks.len() > 20);
        assert!(match order {
            Order::Plays => tracks.is_sorted_by(|a, b| app.plays[&a.uri] >= app.plays[&b.uri]),
            Order::Newest => tracks.is_sorted_by(|a, b| a.album.released >= b.album.released),
        });
    }
    settled(&mut window, "songs");
}

#[test]
fn settings_never_interrupt_a_song_or_touch_the_volume() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Rain on tin").next().unwrap().click();
    window.run_steps(4);
    window.get_by_label("Play all").click();
    window.run_steps(3);
    until(&mut window, "a song plays", |app| app.playing);
    let volume = window.state().app.volume;
    window.get_by_label("Settings (Ctrl+,)").click();
    window.run_steps(4);
    window.get_by_label("Bass boost").click();
    window.run_steps(2);
    let start = Instant::now();
    until(&mut window, "the change is saved", |_| start.elapsed() > Duration::from_secs(3));
    let app = &window.state().app;
    assert!(app.playing && app.is_tuning() && app.volume == volume);
    window.key_press_modifiers(Modifiers::NONE, Key::Escape);
    window.run_steps(2);
    window.get_by_label("Pause").click();
    window.run_steps(2);
    until(&mut window, "the change is applied in the pause", |app| !app.is_tuning());
    let app = &window.state().app;
    assert!(!app.playing && app.volume == volume);
}

fn name_it(window: &mut Harness<'static, Rustle>, name: &str) {
    window.run_steps(4);
    window.event(eframe::egui::Event::Text(name.into()));
    window.run_steps(3);
}

#[test]
fn pressing_settings_again_closes_them() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Discover").next().unwrap().click();
    window.run_steps(4);
    window.get_by_label("Settings (Ctrl+,)").click();
    window.run_steps(4);
    assert_eq!(*window.state().app.view(), View::Settings);
    window.get_by_label("Close settings (Ctrl+,)").click();
    window.run_steps(4);
    assert_eq!(*window.state().app.view(), View::Discover);
    for (_, view) in [("open", View::Settings), ("closed", View::Discover)] {
        window.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
        window.run_steps(4);
        assert_eq!(*window.state().app.view(), view);
    }
}

#[test]
fn likes_and_unlikes_songs() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Liked songs").next().unwrap().click();
    window.run_steps(4);
    let track = crate::demo::track(1);
    let unlike = format!("Unlike {}", track.name);
    let before = window.state().app.pages[&Source::Liked].tracks.len();
    window.get_all_by_label(&unlike).next().unwrap().click();
    window.run_steps(3);
    assert!(!window.state().app.is_liked(track.uri));
    assert_eq!(window.state().app.pages[&Source::Liked].tracks.len(), before - 1);
    // A song from elsewhere comes to the top.
    let list = window.state().app.playlists[11].uri;
    window.state_mut().app.act(Action::Open(View::Page(Source::Item(list))), 0.0, 0.8);
    window.run_steps(4);
    let track = crate::demo::track(11 * 11 + 11);
    assert!(!window.state().app.is_liked(track.uri), "invented songs from 132 on are not liked");
    window.state_mut().app.act(Action::Like(track.clone()), 0.0, 0.8);
    window.run_steps(12);
    shot(&mut window, "like");
    assert!(window.state().app.is_liked(track.uri));
    assert_eq!(window.state().app.pages[&Source::Liked].tracks[0].uri, track.uri);
}

#[test]
fn makes_fills_renames_and_deletes_a_playlist() {
    let mut window = window();
    window.run_steps(4);
    window.get_by_label("New playlist").click();
    name_it(&mut window, "Test ");
    settled(&mut window, "new-playlist");
    window.key_press(Key::Enter);
    window.run_steps(6);
    let list = window.state().app.playlists[0].uri;
    assert_eq!(&*window.state().app.playlists[0].name, "Test");
    let source = Source::Item(list);
    assert_eq!(*window.state().app.view(), View::Page(source.clone()));
    settled(&mut window, "empty-playlist");

    window.get_all_by_label("Liked songs").next().unwrap().click();
    window.run_steps(4);
    let track = crate::demo::track(0);
    for times in [1, 2] {
        window.get_all_by_label(&format!("More for {}", track.name)).next().unwrap().click();
        window.run_steps(4);
        // The menu glides to its place while it opens.
        let entry = |window: &Harness<'static, Rustle>| {
            window.get_by(|node| node.label().is_some_and(|label| label.starts_with("Add to playlist"))).rect()
        };
        let mut place = entry(&window);
        loop {
            window.run_steps(6);
            let before = std::mem::replace(&mut place, entry(&window));
            if before == place {
                break;
            }
        }
        window.get_by(|node| node.label().is_some_and(|label| label.starts_with("Add to playlist"))).click();
        window.run_steps(6);
        if times == 1 {
            settled(&mut window, "song-menu");
        }
        window.get_all_by_label("Test").last().unwrap().click();
        window.run_steps(4);
        if times == 2 {
            settled(&mut window, "twice");
            assert_eq!(window.state().app.pages[&source].tracks.len(), 1, "asks before adding a song twice");
            window.get_by_label("Add again").click();
            window.run_steps(4);
        }
        assert_eq!(window.state().app.pages[&source].tracks.len(), times);
        assert_eq!(window.state().app.playlists[0].total as usize, times);
    }

    window.get_all_by_label("Test").next().unwrap().click();
    window.run_steps(6);
    window.get_all_by_label(&format!("More for {}", track.name)).last().unwrap().click();
    window.run_steps(4);
    window.get_by_label("Remove from this playlist").click();
    window.run_steps(4);
    assert_eq!(window.state().app.pages[&source].tracks.len(), 1);

    window.get_by_label("More for this playlist").click();
    window.run_steps(4);
    window.get_by_label("Rename ...").click();
    name_it(&mut window, "ing");
    window.key_press(Key::Enter);
    window.run_steps(4);
    assert_eq!(&*window.state().app.playlists[0].name, "Testing");

    window.get_by_label("More for this playlist").click();
    window.run_steps(4);
    window.get_by_label("Delete ...").click();
    window.run_steps(4);
    assert!(window.state().app.playlist(list).is_some(), "asks before deleting");
    window.get_by_label("Delete").click();
    window.run_steps(4);
    assert!(window.state().app.playlist(list).is_none());
    assert_eq!(*window.state().app.view(), View::Home);
}

#[test]
fn a_refused_change_is_taken_back() {
    let mut window = window();
    window.run_steps(4);
    let track = crate::demo::track(1);
    window.state_mut().app.act(Action::Like(track.clone()), 0.0, 0.8);
    assert!(!window.state().app.is_liked(track.uri));
    let news = News::Changed(Change::Like(track.uri, false), Err("Try again.".into()));
    window.state().app.post().send(Msg::News(news));
    window.run_steps(3);
    let app = &window.state().app;
    assert!(app.is_liked(track.uri) && app.said.as_ref().unwrap().0.contains("did not work"));
}

#[test]
fn lyrics_follow_the_song() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Rain on tin").next().unwrap().click();
    window.run_steps(4);
    window.get_by_label("Play all").click();
    window.run_steps(3);
    until(&mut window, "a song plays", |app| app.playing);
    window.get_by_label("Lyrics").click();
    window.run_steps(4);
    settled(&mut window, "lyrics-off");
    assert!(window.state().app.words.is_none(), "nothing is asked before they are switched on");
    window.get_by_label("Turn on lyrics").click();
    window.run_steps(4);
    settled(&mut window, "lyrics-start");
    let line = "And took the long way over Harbour Street";
    window.get_by_label(line).click();
    window.run_steps(2);
    until(&mut window, "the song jumps to the line", |app| app.position() >= Duration::from_millis(8300));
    for i in 0..6 {
        window.run_steps(1);
        std::thread::sleep(Duration::from_millis(if std::env::var_os("RUSTLE_SHOTS").is_some() { 90 } else { 1 }));
        window.run_steps(1);
        shot(&mut window, &format!("lyrics-{i}"));
    }
    window.get_by_label("Share").click();
    window.run_steps(3);
    window.get_by_label(line).click();
    window.run_steps(3);
    window.get_by_label("The radio was dreaming in the hall").click();
    window.run_steps(3);
    assert_eq!(window.state().app.quote, Some((2, 4)));
    settled(&mut window, "lyrics-share");
    window.get_by_label("Copy lines").click();
    window.step();
    let copied = window.output().platform_output.commands.iter().any(|command| {
        matches!(command, eframe::egui::OutputCommand::CopyText(text)
            if text.contains("Harbour Street\nThe radio") && text.contains("https://open.spotify.com/track/"))
    });
    window.run_steps(2);
    let app = &window.state().app;
    assert!(app.quote.is_none() && (copied || app.said.is_some()));
    window.get_by_label("Close lyrics").click();
    window.run_steps(3);
    assert!(matches!(window.state().app.view(), View::Page(_)) && window.state().app.playing);
}

#[test]
fn settings_change_the_sound() {
    let mut window = window();
    window.run_steps(4);
    assert_eq!(window.state().app.settings.tuning, None);
    window.get_by_label("Settings (Ctrl+,)").click();
    window.run_steps(4);
    settled(&mut window, "settings");
    window.get_by_label("Very high quality").click();
    window.run_steps(2);
    window.get_by_label("Bass boost").click();
    window.run_steps(2);
    settled(&mut window, "equalizer");
    let tuning = window.state().app.settings.tuning.unwrap();
    assert!(tuning.quality == Quality::VeryHigh && tuning.equalizer && tuning.bands[0] > 0.0);
    window.get_by_label("Equalizer").click();
    window.run_steps(2);
    let (unit, phase) = (eframe::egui::MouseWheelUnit::Point, eframe::egui::TouchPhase::Move);
    let source = eframe::egui::MouseWheelSource::Wheel;
    window.event(eframe::egui::Event::MouseWheel {
        unit,
        delta: vec2(0.0, -900.0),
        phase,
        source,
        modifiers: Modifiers::NONE,
    });
    window.run_steps(40);
    settled(&mut window, "settings-end");
    window.get_by_label("Animations").click();
    window.run_steps(2);
    let app = &window.state().app;
    assert!(!app.settings.tuning.unwrap().equalizer && app.reduced);
}

#[test]
fn rustles_own_dj_talks_and_then_plays_its_set() {
    let mut window = window();
    window.run_steps(4);
    window.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    window.run_steps(4);
    wheel(&mut window, 420.0);
    settled(&mut window, "settings-dj");
    window.get_by_label("Rustle's own DJ").click();
    window.run_steps(20);
    assert!(window.state().app.settings.own_dj);
    window.get_by_label("DJ").click();
    for i in 0..150 {
        window.step();
        if [10, 17, 26].contains(&i) {
            shot(&mut window, &format!("swoosh-{i}"));
        }
    }
    let dj = &window.state().app.dj;
    assert!(dj.on && window.state().app.on_stage().len() == 5 && !dj.line.is_empty());
    assert!(!window.state().app.playing, "no music while the DJ is talking");
    shot(&mut window, "dj");
    until(&mut window, "the DJ is done and music plays", |app| !app.dj.is_talking() && app.playing);
    let app = &window.state().app;
    assert_eq!(app.queue.current().unwrap().uri, app.on_stage()[0].0.uri);
    window.get_by_label("Close").click();
    window.run_steps(120);
    assert!(!window.state().app.dj.swoosh.is_open() && window.state().app.playing);
}

#[test]
fn a_double_click_plays_a_playlist() {
    let mut window = window();
    window.run_steps(4);
    for (index, from_card) in [(1, false), (2, true)] {
        let list = window.state().app.playlists[index].clone();
        let source = Source::Item(list.uri);
        window.state_mut().app.act(Action::Open(View::Home), 0.0, 0.8);
        settled(&mut window, "before-double-click");
        let place = if from_card {
            window.get_all_by_label(&format!("Open {}", list.name)).next().unwrap().rect()
        } else {
            window.get_all_by_label(&list.name).next().unwrap().rect()
        };
        press(&mut window, place.center(), true);
        press(&mut window, place.center(), false);
        window.run_steps(3);
        assert_eq!(*window.state().app.view(), View::Page(source.clone()), "the first click opens it");
        press(&mut window, place.center(), true);
        press(&mut window, place.center(), false);
        window.run_steps(3);
        let app = &window.state().app;
        assert_eq!(app.queue.current().map(|track| track.uri), Some(app.pages[&source].tracks[0].uri));
        assert!(app.playing);
        window.run_steps(60);
    }
}

fn press(window: &mut Harness<'static, Rustle>, at: Pos2, down: bool) {
    window.event(Event::PointerMoved(at));
    window.event(Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed: down,
        modifiers: Modifiers::NONE,
    });
    window.step();
}

fn drag(window: &mut Harness<'static, Rustle>, from: Pos2, to: Pos2, name: &str) {
    press(window, from, true);
    for step in 1..=6 {
        window.event(Event::PointerMoved(from + (to - from) * (step as f32 / 6.0)));
        window.step();
    }
    settled(window, name);
    press(window, to, false);
    // The rows glide to their new places, and the next one is picked up there.
    window.run_steps(40);
}

#[test]
fn songs_are_dragged_to_a_new_place_and_to_a_playlist() {
    let mut window = window();
    window.run_steps(4);
    let list = window.state().app.playlists[0].clone();
    let source = Source::Item(list.uri);
    window.state_mut().app.act(Action::Open(View::Page(source.clone())), 0.0, 0.8);
    settled(&mut window, "playlist");
    let songs = |window: &Harness<'static, Rustle>, source: &Source| -> Vec<_> {
        window.state().app.pages[source].tracks.iter().map(|track| track.uri).collect()
    };
    let before = songs(&window, &source);
    let row = |window: &Harness<'static, Rustle>, index: usize| {
        let name = window.state().app.pages[&source].tracks[index].name.clone();
        let more = window.get_all_by_label(&format!("More for {name}")).next().unwrap().rect();
        more.center() - vec2(260.0, 0.0)
    };
    let (first, third) = (row(&window, 0), row(&window, 2));
    drag(&mut window, first, third + vec2(0.0, 24.0), "dragging");
    let after = songs(&window, &source);
    assert_eq!(after[..3], [before[1], before[2], before[0]]);
    let (first, third) = (row(&window, 0), row(&window, 2));
    drag(&mut window, third, first - vec2(0.0, 24.0), "dragging-up");
    assert_eq!(songs(&window, &source), before);

    let other = window.state().app.playlists[1].clone();
    let target = window.get_all_by_label(&other.name).next().unwrap().rect().center();
    let from = row(&window, 1);
    drag(&mut window, from, target, "dropping");
    assert_eq!(songs(&window, &source), before, "the song stays where it was");
    let added = window.state().app.playlists[1].total == other.total + 1;
    assert!(added || window.state().app.dialog.is_some(), "added, or asks because it is there already");
}

#[test]
fn folders_open_and_albums_are_saved() {
    let mut window = window();
    window.run_steps(4);
    let inside = window.state().app.playlists.iter().find(|list| !list.folders.is_empty()).unwrap().name.clone();
    let count = |window: &Harness<'static, Rustle>| window.query_all_by_label(&inside).count();
    let closed = count(&window);
    window.get_by_label("Evenings").click();
    window.run_steps(4);
    assert_eq!(count(&window), closed + 1);
    settled(&mut window, "folder");
    window.get_by_label("Evenings").click();
    window.run_steps(4);
    assert_eq!(count(&window), closed);

    window.get_by_label("Albums").click();
    window.run_steps(4);
    settled(&mut window, "albums");
    let album = crate::demo::track(0).album;
    let uri = album.uri.unwrap();
    assert!(!window.state().app.is_saved(uri));
    window.state_mut().app.act(Action::Open(View::Page(Source::Item(uri))), 0.0, 0.8);
    window.run_steps(4);
    window.get_by_label(&format!("Like album {}", album.name)).click();
    window.run_steps(4);
    assert!(window.state().app.is_saved(uri));
    settled(&mut window, "saved-album");
    window.get_by_label(&format!("Unlike album {}", album.name)).click();
    window.run_steps(4);
    assert!(!window.state().app.is_saved(uri));
}

#[test]
fn lyrics_fill_the_whole_screen() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Liked songs").next().unwrap().click();
    window.run_steps(6);
    window.get_by_label("Play all").click();
    window.run_steps(4);
    window.state_mut().app.settings.lyrics = true;
    window.state_mut().app.act(Action::Toggle(View::Lyrics), 0.0, 0.8);
    window.run_steps(4);
    window.key_press(Key::F11);
    window.run_steps(40);
    assert!(window.state().app.immersed);
    settled(&mut window, "lyrics-full");
    window.key_press(Key::Escape);
    window.run_steps(40);
    assert!(!window.state().app.immersed);
    assert_eq!(*window.state().app.view(), View::Lyrics, "only leaves the full screen");
}

#[test]
fn the_songs_that_come_next_can_be_used() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Liked songs").next().unwrap().click();
    window.run_steps(6);
    window.get_by_label("Play all").click();
    settled(&mut window, "next-up");
    let songs: Vec<_> = window.state().app.queue.upcoming().take(6).cloned().collect();
    let place = |window: &Harness<'static, Rustle>, index: usize| {
        let label = format!("Next: {}, {}", songs[index].name, songs[index].artist_line());
        window.get_all_by_label(&label).next().unwrap().rect()
    };

    let at = place(&window, 1);
    window.event(Event::PointerMoved(at.center()));
    window.run_steps(12);
    let button = |pressed| Event::PointerButton {
        pos: at.center(),
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    window.event(button(true));
    window.step();
    window.event(button(false));
    window.run_steps(4);
    settled(&mut window, "next-menu");
    window.get_by_label("Add to queue").click();
    window.run_steps(4);
    assert_eq!(window.state().app.queue.added().next().map(|track| track.uri), Some(songs[1].uri));

    let list = window.state().app.playlists[0].clone();
    let target = window.get_all_by_label(&list.name).next().unwrap().rect().center();
    let from = place(&window, 2).center();
    drag(&mut window, from, target, "next-dropping");
    let app = &window.state().app;
    assert!(app.playlists[0].total == list.total + 1 || app.dialog.is_some());
    window.state_mut().app.dialog = None;
    window.run_steps(40);

    let at = place(&window, 3).center();
    for down in [true, false, true, false] {
        press(&mut window, at, down);
    }
    window.run_steps(4);
    assert_eq!(window.state().app.queue.current().map(|track| track.uri), Some(songs[3].uri));
}

#[test]
fn a_playlist_gets_a_picture() {
    let mut window = window();
    window.run_steps(4);
    let list = window.state().app.playlists[0].uri;
    window.state_mut().app.act(Action::Open(View::Page(Source::Item(list))), 0.0, 0.8);
    settled(&mut window, "own-playlist");
    let art = window.get_by_label("Change the picture").rect();
    window.event(Event::PointerMoved(art.center()));
    settled(&mut window, "change-picture");
    window.state().app.post().send(Msg::Picked(list, Some("some.png".into())));
    window.run_steps(6);
    let app = &window.state().app;
    assert_eq!(app.playlists[0].images.len(), 1);
    assert_eq!(app.pages[&Source::Item(list)].head.images, app.playlists[0].images);
}

#[test]
fn a_page_swooshes_in() {
    let mut window = window();
    window.run_steps(4);
    window.state_mut().app.settings.lyrics = true;
    window.get_all_by_label("Liked songs").next().unwrap().click();
    window.run_steps(6);
    window.get_by_label("Play all").click();
    window.run_steps(4);
    window.state_mut().app.act(Action::Toggle(View::Lyrics), 0.0, 0.8);
    for name in ["swoosh-1", "swoosh-2", "swoosh-3"] {
        window.step();
        shot(&mut window, name);
        std::thread::sleep(Duration::from_millis(60));
    }
}

fn click_with(window: &mut Harness<'static, Rustle>, at: Pos2, button: PointerButton) {
    window.event(Event::PointerMoved(at));
    window.step();
    for pressed in [true, false] {
        window.event(Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE });
        window.step();
    }
    window.run_steps(4);
}

#[test]
fn right_click_works_on_links_and_side_buttons_turn_pages() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Liked songs").next().unwrap().click();
    window.run_steps(6);
    let liked = View::Page(Source::Liked);
    window.get_by_label("Play all").click();
    settled(&mut window, "before-right-click");
    let track = window.state().app.queue.current().unwrap().clone();
    let artist = track.artists[0].name.clone();
    let title: Vec<Pos2> = window.get_all_by_label(&track.name).map(|node| node.rect().center()).collect();
    let artists: Vec<Pos2> = window.get_all_by_label(&artist).map(|node| node.rect().center()).collect();
    // The title in the bar below, and the artist in the list, in the panel and in the bar.
    let bar = title.into_iter().find(|at| at.y > 740.0).unwrap();
    let list = artists.iter().find(|at| at.x < 900.0 && at.y < 740.0).unwrap();
    let panel = artists.iter().find(|at| at.x > 900.0).unwrap();
    let below = artists.iter().find(|at| at.y > 740.0).unwrap();
    for (at, name) in [(bar, "bar-menu"), (*below, "bar-artist-menu"), (*list, "list-menu"), (*panel, "panel-menu")] {
        click_with(&mut window, at, PointerButton::Secondary);
        settled(&mut window, name);
        assert!(window.query_by_label("Add to queue").is_some(), "{name}");
        assert_eq!(*window.state().app.view(), liked);
        window.key_press(Key::Escape);
        window.run_steps(30);
        assert!(window.query_by_label("Add to queue").is_none(), "{name} closes");
    }
    click_with(&mut window, bar, PointerButton::Extra1);
    assert_eq!(*window.state().app.view(), View::Home);
    click_with(&mut window, bar, PointerButton::Extra2);
    assert_eq!(*window.state().app.view(), liked);
}

#[test]
fn discover_plays_picks_and_shows_other_things() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Discover").next().unwrap().click();
    window.run_steps(6);
    settled(&mut window, "discover");
    window.get_all_by(|node| node.label().is_some_and(|label| label.starts_with("Show "))).nth(2).unwrap().click();
    settled(&mut window, "discover-other");
    let source = Source::Mix(crate::discover::PICKS.into());
    let track = window.state().app.pages[&source].tracks[1].clone();
    let label = format!("Pick: {}, {}", track.name, track.artist_line());
    window.event(Event::MouseWheel {
        unit: eframe::egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -440.0),
        phase: eframe::egui::TouchPhase::Move,
        source: eframe::egui::MouseWheelSource::Unknown,
        modifiers: Modifiers::NONE,
    });
    window.run_steps(30);
    settled(&mut window, "discover-below");
    let row = window.get_by_label(&label).rect();
    click_with(&mut window, pos2(row.left() + 20.0, row.center().y), PointerButton::Primary);
    assert_eq!(window.state().app.queue.current().map(|track| track.uri), Some(track.uri));
    window.set_size(vec2(1720.0, 1000.0));
    window.run_steps(4);
    settled(&mut window, "discover-wide");
}

#[test]
fn home_follows_the_day_and_plays_what_was_played() {
    let mut window = window();
    window.run_steps(6);
    for (hour, name) in [(8, "morning"), (15, "afternoon"), (20, "evening"), (23, "night")] {
        window.state_mut().app.hour = match hour {
            8 => || 8,
            15 => || 15,
            20 => || 20,
            _ => || 23,
        };
        settled(&mut window, &format!("home-{name}"));
    }
    window.set_size(vec2(1720.0, 1000.0));
    settled(&mut window, "home-wide");
    // One that was not skipped. Which one that is depends on the day.
    let app = &window.state().app;
    let heard = |track: &&rustle_core::Track| app.history.times(track) > 0;
    let track = app.recent.songs.iter().take(3).find(heard).expect("one of the last three").clone();
    let row = window.get_by_label(&format!("Played: {}, {}", track.name, track.artist_line())).rect();
    click_with(&mut window, pos2(row.left() + 20.0, row.center().y), PointerButton::Primary);
    assert_eq!(window.state().app.queue.current().map(|track| track.uri), Some(track.uri));
    assert!(window.state().app.times > 0);
    window.set_size(vec2(1280.0, 820.0));
    settled(&mut window, "heard-before");
}

#[test]
fn lyrics_can_be_shown_in_latin_letters() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Liked songs").next().unwrap().click();
    window.run_steps(6);
    window.get_by_label("Play all").click();
    window.run_steps(4);
    window.state_mut().app.settings.lyrics = true;
    window.state_mut().app.act(Action::Toggle(View::Lyrics), 0.0, 0.8);
    until(&mut window, "Windows has rewritten the lines", |app| app.latin.is_some());
    window.run_steps(3);
    window.get_by_label("Romanize").click();
    window.run_steps(3);
    assert!(window.state().app.settings.romanize);
    let (_, lines) = window.state().app.latin.clone().unwrap();
    assert_eq!(lines.iter().flatten().collect::<Vec<_>>(), ["Unesi menya domoy, gde yeshcho gorit okno"]);
    let part = 76.0 / window.state().app.length().as_secs_f32();
    window.state_mut().app.act(Action::Seek(part), 0.0, 0.8);
    window.run_steps(30);
    settled(&mut window, "lyrics-latin");
    window.get_by_label("Romanize").click();
    window.run_steps(3);
    assert!(!window.state().app.settings.romanize);
}

#[test]
fn a_playlist_without_songs_looks_right() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Rain on tin").next().unwrap().click();
    window.run_steps(6);
    let View::Page(source) = window.state().app.view().clone() else { panic!("not a page") };
    let page = window.state_mut().app.pages.get_mut(&source).unwrap();
    page.tracks.clear();
    (page.head.total, page.head.subtitle) = (0, String::new());
    settled(&mut window, "playlist-empty");
}

/// Turns the wheel over the page.
fn wheel(window: &mut Harness<'static, Rustle>, down: f32) {
    window.event(Event::PointerMoved(pos2(620.0, 420.0)));
    window.event(Event::MouseWheel {
        unit: eframe::egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -down),
        phase: eframe::egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: eframe::egui::MouseWheelSource::Unknown,
    });
    window.run_steps(40);
}

#[test]
fn the_statistics_show_what_was_heard() {
    let mut window = window();
    window.run_steps(4);
    window.get_by_label("Statistics").click();
    window.run_steps(4);
    let app = &window.state().app;
    assert_eq!(*app.view(), View::Stats);
    let week = app.stats.listening.clone();
    assert!(week.totals.songs > 20 && week.columns.len() == 7 && week.before.is_some());
    settled(&mut window, "stats");
    window.get_by_label("30 days of listening").click();
    window.run_steps(4);
    let month = &window.state().app.stats.listening;
    assert!(month.columns.len() == 30 && month.totals.ms > week.totals.ms);
    window.run_steps(70);
    settled(&mut window, "stats-month");
    window.get_by_label("All time of listening").click();
    window.run_steps(70);
    settled(&mut window, "stats-all");
    wheel(&mut window, 640.0);
    settled(&mut window, "stats-hours");
    wheel(&mut window, 640.0);
    settled(&mut window, "stats-spotify");
    let before = window.state().app.stats.favourites.len();
    window.get_by_label("6 months of favourites").click();
    window.run_steps(8);
    assert_eq!((before, window.state().app.stats.favourites.len()), (1, 2));
    wheel(&mut window, 640.0);
    settled(&mut window, "stats-library");
    wheel(&mut window, 440.0);
    settled(&mut window, "stats-growth");
    wheel(&mut window, 2000.0);
    settled(&mut window, "stats-end");
    window.set_size(vec2(1720.0, 1000.0));
    wheel(&mut window, -9000.0);
    window.run_steps(20);
    window.event(Event::PointerMoved(pos2(900.0, 470.0)));
    window.run_steps(10);
    settled(&mut window, "stats-wide");
    wheel(&mut window, 940.0);
    settled(&mut window, "stats-wide-2");
    wheel(&mut window, 940.0);
    window.event(Event::PointerMoved(pos2(1150.0, 420.0)));
    window.run_steps(10);
    settled(&mut window, "stats-wide-3");
}

#[test]
fn the_statistics_explain_what_is_missing() {
    let mut window = window();
    window.set_size(vec2(860.0, 560.0));
    window.run_steps(4);
    window.get_by_label("Statistics").click();
    window.run_steps(4);
    let answer = News::Favourites(Span::Weeks, Err("Spotify did not answer.".into()));
    window.state().app.post().send(Msg::News(answer));
    window.state_mut().app.stats.listening = Listening::default();
    window.run_steps(30);
    settled(&mut window, "stats-empty");
    wheel(&mut window, 200.0);
    window.get_by_label("Try again").click();
    window.run_steps(8);
    assert!(window.state().app.stats.favourites[&Span::Weeks].is_ok());
    window.state_mut().app.act(Action::Period(Period::Month), 0.0, 0.8);
    window.run_steps(8);
    wheel(&mut window, 330.0);
    settled(&mut window, "stats-small");
    // Every number leads somewhere.
    let artist = window.state().app.stats.listening.artists[1].0.clone();
    wheel(&mut window, 420.0);
    let bar = format!("{artist}: {}", spoken(window.state().app.stats.listening.artists[1].1));
    window.get_by_label(&bar).click();
    window.run_steps(6);
    let View::Page(Source::Item(uri)) = *window.state().app.view() else { panic!("no artist was opened") };
    assert_eq!(window.state().app.pages[&Source::Item(uri)].head.title, artist);
}

#[test]
fn the_window_opens_and_closes_in_a_whirl() {
    let mut window = window();
    window.run_steps(30);
    settled(&mut window, "opened");
    let places = |window: &Harness<'static, Rustle>| {
        ["Position", "Statistics", "DJ", "Settings (Ctrl+,)"].map(|name| window.get_by_label(name).rect())
    };
    let before = places(&window);
    window.state_mut().app.show = Show::Coming(0.0);
    film(&mut window, "opens", 12, 5);
    assert_eq!(window.state().app.show, Show::Over, "only once");
    assert_eq!(places(&window), before);

    let asked = |window: &Harness<'static, Rustle>, command: ViewportCommand| {
        window.output().viewport_output[&ViewportId::ROOT].commands.contains(&command)
    };
    let close = |window: &mut Harness<'static, Rustle>| {
        window.input_mut().viewports.entry(ViewportId::ROOT).or_default().events.push(ViewportEvent::Close);
        window.step();
        window.input_mut().viewports.entry(ViewportId::ROOT).or_default().events.clear();
    };
    close(&mut window);
    assert!(asked(&window, ViewportCommand::CancelClose), "it waits for the show");
    film(&mut window, "closes", 6, 4);
    assert!(!asked(&window, ViewportCommand::Close));
    window.run_steps(4);
    assert!(asked(&window, ViewportCommand::Close), "and then it closes");
    close(&mut window);
    assert!(!asked(&window, ViewportCommand::CancelClose));
}

#[test]
fn what_is_on_its_way_arrives_although_the_window_is_closed() {
    let mut window = window();
    window.run_steps(4);
    window.state_mut().app.reduced = true;
    let playlist = window.state().app.playlists[1].uri;
    let images = |window: &Harness<'static, Rustle>| {
        let mut playlists = window.state().app.playlists.iter();
        playlists.find(|entry| entry.uri == playlist).unwrap().images.clone()
    };
    let before = images(&window);
    let told = |window: &Harness<'static, Rustle>, command: ViewportCommand| {
        window.output().viewport_output[&ViewportId::ROOT].commands.contains(&command)
    };
    // Whether the program stays then.
    let close = |window: &mut Harness<'static, Rustle>| {
        window.input_mut().viewports.entry(ViewportId::ROOT).or_default().events.push(ViewportEvent::Close);
        window.step();
        window.input_mut().viewports.entry(ViewportId::ROOT).or_default().events.clear();
        told(window, ViewportCommand::CancelClose)
    };
    let send = |window: &mut Harness<'static, Rustle>| {
        window.state().app.post().send(Msg::Picked(playlist, Some("picture.png".into())));
        window.step();
        assert!(window.state().app.is_sending());
    };
    window.key_press(Key::Space);
    window.run_steps(2);
    send(&mut window);
    assert!(close(&mut window) && told(&window, ViewportCommand::Visible(false)));
    assert!(!window.state().app.playing, "nobody expects music from a closed window");
    assert!(!close(&mut window), "whoever asks again means it");

    // It may be started again in the meantime.
    window.state().app.post().send(Msg::System(SystemEvent::Launched(Vec::new())));
    window.step();
    assert!(told(&window, ViewportCommand::Visible(true)) && !told(&window, ViewportCommand::Close));
    until(&mut window, "the picture is there", |app| !app.is_sending());
    let after = images(&window);
    assert!(after != before && !told(&window, ViewportCommand::Close), "it is open again");
    assert!(!close(&mut window), "nothing is on its way any more");

    window.state_mut().stays_until = None;
    send(&mut window);
    assert!(close(&mut window));
    window.step();
    assert!(told(&window, ViewportCommand::CancelClose) && !told(&window, ViewportCommand::Close));
    until(&mut window, "the picture is there", |app| !app.is_sending());
    window.step();
    assert!(told(&window, ViewportCommand::Close) && !told(&window, ViewportCommand::CancelClose));

    send(&mut window);
    window.state_mut().stays_until = Some(Instant::now());
    window.step();
    assert!(told(&window, ViewportCommand::Close), "but it does not stay forever");
}

#[test]
fn a_window_that_nobody_sees_or_wants_to_wait_for_closes_at_once() {
    let mut window = window();
    window.run_steps(4);
    let close = |window: &mut Harness<'static, Rustle>, minimized: bool| {
        let seen = window.input_mut().viewports.entry(ViewportId::ROOT).or_default();
        (seen.minimized, seen.events) = (Some(minimized), vec![ViewportEvent::Close]);
        window.step();
        window.output().viewport_output[&ViewportId::ROOT].commands.contains(&ViewportCommand::CancelClose)
    };
    assert!(!close(&mut window, true), "minimized");
    window.state_mut().app.reduced = true;
    assert!(!close(&mut window, false), "without animations");
    window.state_mut().app.reduced = false;
    assert!(close(&mut window, false), "but usually with the show");
    assert!(!close(&mut window, false), "unless asked twice");
}

/// While the window is minimized, only `logic` is called.
#[test]
fn music_goes_on_while_the_window_is_minimized() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Rain on tin").next().unwrap().click();
    window.run_steps(4);
    window.get_by_label("Play all").click();
    window.run_steps(3);
    until(&mut window, "a song plays", |app| app.playing);
    let ctx = window.ctx.clone();
    let song = |window: &Harness<'static, Rustle>| window.state().app.queue.current().map(|track| track.uri);
    let first = song(&window);
    window.state().app.post().send(Msg::System(SystemEvent::Next));
    let start = Instant::now();
    while song(&window) == first || !window.state().app.playing {
        assert!(start.elapsed() < Duration::from_secs(20), "the next song does not play");
        std::thread::sleep(Duration::from_millis(10));
        eframe::App::logic(window.state_mut(), &ctx, &mut eframe::Frame::_new_kittest());
    }
    window.state().app.post().send(Msg::System(SystemEvent::Pause));
    eframe::App::logic(window.state_mut(), &ctx, &mut eframe::Frame::_new_kittest());
    assert!(!window.state().app.playing);
}

#[test]
fn covers_fly_to_their_page_and_to_the_queue() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Discover").next().unwrap().click();
    window.run_steps(4);
    settled(&mut window, "discover");
    window.get_all_by_label("Rain on tin").next().unwrap().click();
    film(&mut window, "flight", 6, 5);
    settled(&mut window, "landed");
    let View::Page(source) = window.state().app.view().clone() else { panic!("no page was opened") };
    let track = window.state().app.pages[&source].tracks[1].clone();
    let row = window.get_by_label(&format!("{}, {}", track.name, track.artist_line())).rect();
    window.event(Event::PointerMoved(row.center()));
    window.step();
    for pressed in [true, false] {
        let button = PointerButton::Secondary;
        window.event(Event::PointerButton { pos: row.center(), button, pressed, modifiers: Modifiers::NONE });
        window.step();
    }
    film(&mut window, "menu", 6, 2);
    window.get_by_label("Add to queue").click();
    film(&mut window, "queued", 9, 6);
    assert_eq!(window.state().app.queue.added().next().map(|track| track.uri), Some(track.uri));
    // The play button starts it.
    window.get_by_label("Play").click();
    window.run_steps(6);
    assert_eq!(window.state().app.queue.current().map(|track| track.uri), Some(track.uri));
    assert!(window.state().app.playing);
}

#[test]
fn a_new_song_pushes_the_old_one_away() {
    let mut window = window();
    window.run_steps(4);
    window.get_all_by_label("Liked songs").next().unwrap().click();
    window.run_steps(6);
    window.get_by_label("Play all").click();
    settled(&mut window, "playing");
    let song = |window: &Harness<'static, Rustle>| window.state().app.queue.current().map(|track| track.uri);
    // The next one is from another album, so it has another cover.
    for _ in 0..3 {
        window.get_by_label("Next (Ctrl+Right)").click();
        window.run_steps(4);
    }
    window.run_steps(40);
    let first = song(&window);
    window.get_by_label("Next (Ctrl+Right)").click();
    film(&mut window, "next", 6, 5);
    assert!(song(&window) != first && window.state().app.song_from > 0.0);
    // After three seconds, the button would only start the same song again. On a busy computer
    // the pictures alone take longer than that.
    window.state_mut().app.act(Action::Seek(0.0), 0.0, 0.8);
    window.get_by_label("Previous (Ctrl+Left)").click();
    film(&mut window, "previous", 6, 5);
    assert!(song(&window) == first && window.state().app.song_from < 0.0);
    window.get_by_label("Shuffle (Ctrl+S)").click();
    film(&mut window, "shuffle", 6, 5);
    window.get_by_label("Repeat (Ctrl+R)").click();
    film(&mut window, "repeat", 6, 5);
    window.get_by_label("Mute (M)").click();
    film(&mut window, "mute", 6, 3);
    window.state_mut().app.act(Action::Seek(0.7), 0.0, 0.8);
    window.set_pixels_per_point(2.0);
    film(&mut window, "waves", 4, 12);
    window.get_by_label("Pause").click();
    film(&mut window, "pause", 4, 12);
}

#[test]
fn songs_glide_when_they_are_sorted() {
    let mut window = window();
    window.run_steps(4);
    let artist = window.state().app.playlists[0].uri;
    window.state_mut().app.act(Action::Open(View::Page(Source::Item(artist))), 0.0, 0.8);
    window.run_steps(6);
    let track = window.state().app.pages[&Source::Item(artist)].tracks[0].clone();
    let artist = track.artists[0].uri.unwrap();
    let songs = Source::Songs(artist);
    window.state_mut().app.act(Action::Open(View::Page(songs.clone())), 0.0, 0.8);
    until(&mut window, "all songs are there", |app| app.pages.get(&songs).is_some_and(|page| page.complete));
    settled(&mut window, "sort-before");
    let order = |window: &Harness<'static, Rustle>| -> Vec<_> {
        window.state().app.pages[&songs].tracks.iter().map(|track| track.uri).collect()
    };
    let before = order(&window);
    window.get_by_label("Sort by plays").click();
    film(&mut window, "sort", 6, 4);
    settled(&mut window, "sort-after");
    assert_ne!(order(&window), before);
}

/// How much work the pages are while a song plays. Thirty pictures per second are drawn then.
#[test]
#[ignore = "only measures: run it alone, with --release and --nocapture"]
fn measures_what_a_picture_costs() {
    let mut window = window();
    window.run_steps(4);
    window.state_mut().app.settings.lyrics = true;
    window.state_mut().app.act(Action::Open(View::Page(Source::Liked)), 0.0, 0.8);
    window.run_steps(6);
    window.get_by_label("Play all").click();
    window.run_steps(6);
    window.state_mut().app.act(Action::Seek(0.5), 0.0, 0.8);
    let views = [
        ("songs", View::Page(Source::Liked)),
        ("home", View::Home),
        ("discover", View::Discover),
        ("statistics", View::Stats),
        ("profile", View::Profile),
        ("settings", View::Settings),
        ("lyrics", View::Lyrics),
    ];
    for (name, view) in views {
        window.state_mut().app.act(Action::Open(view), 0.0, 0.8);
        for _ in 0..90 {
            window.step();
            std::thread::sleep(Duration::from_millis(12));
        }
        let (start, mut triangles) = (Instant::now(), 0);
        for _ in 0..200 {
            window.step();
            let output = window.output();
            let meshes = window.ctx.tessellate(output.shapes.clone(), output.pixels_per_point);
            let count = |mesh: &eframe::egui::ClippedPrimitive| match &mesh.primitive {
                eframe::egui::epaint::Primitive::Mesh(mesh) => mesh.indices.len() / 3,
                _ => 0,
            };
            triangles = meshes.iter().map(count).sum();
        }
        println!("{name}: {:.2} ms, {triangles} triangles", start.elapsed().as_secs_f64() * 5.0);
    }
}
