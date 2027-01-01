//! The DJ at work, with an invented one who is silent but takes his time.

use rustle_core::Uri;
use rustle_spotify::News;

use super::*;
use crate::demo;

fn act(window: &mut Harness<'static, Rustle>, action: Action) {
    window.state_mut().app.act(action, 0.0, 0.8);
    window.run_steps(2);
}

fn now_playing(app: &App) -> Uri {
    app.queue.current().unwrap().uri
}

/// Presses the button, and waits until he begins to say something.
fn invite(window: &mut Harness<'static, Rustle>) {
    window.run_steps(4);
    window.get_by_label("DJ").click();
    window.run_steps(3);
    let app = &window.state().app;
    assert!(app.dj.on && app.dj.waiting && !app.playing);
    until(window, "he has songs", |app| app.dj.is_talking());
}

#[test]
fn spotifys_dj_says_something_between_his_sets() {
    let mut window = window();
    invite(&mut window);
    let (first, second) = (demo::dj(None), demo::dj(Some("second")));
    let app = &window.state().app;
    assert_eq!((&*app.dj.line, app.dj.said()), (&*first.picks[0].intro.as_ref().unwrap().text, 0.0));
    assert!(app.dj.is_spotifys() && !app.playing && app.on_stage().len() == 5);
    until(&mut window, "he is in the middle of it", |app| app.dj.said() > 0.4);
    window.run_steps(60);
    shot(&mut window, "spotify-dj");

    // He can be paused like a song, with the keyboard as well as from Windows.
    window.key_press(Key::Space);
    window.run_steps(3);
    let said = window.state().app.dj.said();
    assert!(window.state().app.dj.is_talking() && !window.state().app.is_busy());
    std::thread::sleep(Duration::from_millis(400));
    window.run_steps(2);
    assert!(window.state().app.dj.said() - said < 0.05, "he goes on talking");
    window.state().app.post().send(Msg::System(SystemEvent::Play));
    window.run_steps(3);
    for event in window.state_mut().app.receive() {
        window.state_mut().app.system(&event, 0.0);
    }
    until(&mut window, "he goes on", |app| app.is_busy() && app.dj.said() > said + 0.05);

    // One press for the music, and the songs follow each other.
    act(&mut window, Action::Next);
    until(&mut window, "his first song plays", |app| app.playing);
    let app = &window.state().app;
    assert!(!app.dj.is_talking() && now_playing(app) == first.picks[0].track.uri);
    act(&mut window, Action::Seek(0.9999));
    let next = first.picks[1].track.uri;
    until(&mut window, "the second one follows", |app| app.playing && now_playing(app) == next);
    window.run_steps(40);
    shot(&mut window, "spotify-dj-music");

    // At the end of the set he talks about it, and then about the next one.
    act(&mut window, Action::Jump(Place::Own(2)));
    let last = first.picks[4].track.uri;
    until(&mut window, "the last song plays", |app| app.playing && now_playing(app) == last);
    std::thread::sleep(demo::MOMENT * 2 + Duration::from_millis(300));
    window.run_steps(3);
    act(&mut window, Action::Seek(0.9999));
    until(&mut window, "the song is over", |app| !app.playing);
    until(&mut window, "he talks", |app| app.dj.is_talking());
    let app = &window.state().app;
    assert!(!app.dj.waiting && app.dj.line.starts_with("That was"), "{}", app.dj.line);
    until(&mut window, "he goes on to the next set", |app| !app.dj.line.starts_with("That was"));
    let app = &window.state().app;
    assert_eq!(app.dj.line, second.picks[0].intro.as_ref().unwrap().text);
    assert_eq!(app.on_stage()[0].0.uri, second.picks[0].track.uri);
    act(&mut window, Action::Next);
    until(&mut window, "the next set plays", |app| app.playing);
    assert_eq!(now_playing(&window.state().app), second.picks[0].track.uri);
}

#[test]
fn the_dj_knows_what_to_say_when_songs_are_skipped() {
    let mut window = window();
    invite(&mut window);
    act(&mut window, Action::Next);
    until(&mut window, "music plays", |app| app.playing);
    let first = now_playing(&window.state().app);
    act(&mut window, Action::Next);
    until(&mut window, "the next song plays", |app| app.playing && now_playing(app) != first);
    assert!(!window.state().app.dj.is_talking(), "he has nothing to say about this one");

    // Something else, please.
    window.get_by_label("Other songs").click();
    window.run_steps(3);
    let second = demo::dj(Some("second"));
    until(&mut window, "he has other songs", |app| app.dj.is_talking());
    let app = &window.state().app;
    assert_eq!(app.dj.line, second.picks[0].jump.as_ref().unwrap().text);
    assert!(!app.playing);
    act(&mut window, Action::Next);
    until(&mut window, "they play", |app| app.playing);
    assert_eq!(now_playing(&window.state().app), second.picks[0].track.uri);

    // Back to a song while he is talking about it, and past the end of the set.
    act(&mut window, Action::Jump(Place::Own(3)));
    let last = second.picks[4].track.uri;
    until(&mut window, "the last song plays", |app| app.playing && now_playing(app) == last);
    act(&mut window, Action::Seek(0.9999));
    until(&mut window, "he talks about it", |app| app.dj.is_talking());
    act(&mut window, Action::Previous);
    until(&mut window, "it plays once more", |app| app.playing);
    let app = &window.state().app;
    assert!(!app.dj.is_talking() && app.dj.on && now_playing(app) == last);
    // He has announced the next set already, so that is what follows.
    act(&mut window, Action::Next);
    let third = demo::dj(None).picks[0].track.uri;
    until(&mut window, "the announced set plays", |app| app.playing && now_playing(app) == third);
    assert!(!window.state().app.dj.is_talking() && !window.state().app.dj.waiting);

    // Any other choice sends him away.
    act(&mut window, Action::PlayAll(rustle_spotify::Source::Liked));
    until(&mut window, "the liked songs play", |app| app.playing && !app.dj.on);
    assert!(!window.state().app.dj.is_talking());
}

#[test]
fn nothing_else_begins_while_he_is_on_the_way() {
    let mut window = window();
    window.run_steps(4);
    act(&mut window, Action::PlayAll(rustle_spotify::Source::Liked));
    until(&mut window, "music plays", |app| app.playing);
    let before = now_playing(&window.state().app);
    window.get_by_label("DJ").click();
    window.run_steps(6);
    act(&mut window, Action::Next);
    let app = &window.state().app;
    assert!(app.dj.waiting && !app.playing && now_playing(app) == before);
    window.run_steps(6);
    shot(&mut window, "spotify-dj-waiting");

    // One recording does not arrive while there is still time, so it is asked for again.
    until(&mut window, "he has songs", |app| app.dj.is_talking());
    act(&mut window, Action::Next);
    until(&mut window, "his first song plays", |app| app.playing);
    act(&mut window, Action::Jump(Place::Own(3)));
    let set = demo::dj(None);
    let last = set.picks[4].track.uri;
    until(&mut window, "the last song plays", |app| app.playing && now_playing(app) == last);
    std::thread::sleep(demo::MOMENT * 2);
    window.run_steps(3);
    let outro = set.picks[4].outro.clone().unwrap();
    window.state().app.post().send(Msg::News(News::Voice(outro.clone(), Err("It is gone.".into()))));
    window.run_steps(3);
    act(&mut window, Action::Seek(0.9999));
    until(&mut window, "he says it all the same", |app| app.dj.line == outro.text && app.dj.said() > 0.1);
}

#[test]
fn the_music_goes_on_without_his_voice() {
    let mut window = window();
    invite(&mut window);
    let intro = demo::dj(None).picks[0].intro.clone().unwrap();
    window.state().app.post().send(Msg::News(News::Voice(intro.clone(), Err("It is gone.".into()))));
    window.run_steps(2);
    let app = &window.state().app;
    assert!(!app.dj.is_talking() && app.dj.line == intro.text, "what he meant to say can still be read");
    until(&mut window, "the music plays", |app| app.playing);
    assert_eq!(now_playing(&window.state().app), demo::dj(None).picks[0].track.uri);
}

#[test]
fn rustles_own_dj_steps_in() {
    let mut window = window();
    window.run_steps(4);
    window.get_by_label("DJ").click();
    window.run_steps(2);
    let refusal = News::Picks(Err("Spotify has no DJ for this account.".into()));
    window.state().app.post().send(Msg::News(refusal));
    window.run_steps(2);
    until(&mut window, "the other one talks", |app| app.dj.is_talking());
    let app = &window.state().app;
    assert!(app.dj.on && !app.dj.is_spotifys() && app.on_stage().len() == 5);
    let said = app.said.as_ref().unwrap().0.to_string();
    assert_eq!(said, "Spotify has no DJ for this account. Rustle's own DJ takes over.");
    // Nobody is confused by an answer that comes too late.
    std::thread::sleep(demo::MOMENT);
    window.run_steps(3);
    assert!(!window.state().app.dj.is_spotifys());
    act(&mut window, Action::Next);
    until(&mut window, "music plays", |app| app.playing);
    // The next time, Spotify's DJ gets another chance.
    act(&mut window, Action::PlayAll(rustle_spotify::Source::Liked));
    act(&mut window, Action::OtherSongs);
    until(&mut window, "he is back", |app| app.dj.is_spotifys());
}
