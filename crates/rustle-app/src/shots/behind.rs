//! What lies behind something else cannot be used by accident, and the keyboard reaches the rest.

use eframe::egui::{Rect, Shape};

use super::*;

fn focused(window: &Harness<'static, Rustle>) -> Option<Rect> {
    let id = window.ctx.memory(|memory| memory.focused())?;
    window.ctx.read_response(id).map(|response| response.rect)
}

fn act(window: &mut Harness<'static, Rustle>, action: Action) {
    window.state_mut().app.act(action, 0.0, 0.8);
    window.run_steps(6);
}

fn arrive(window: &mut Harness<'static, Rustle>) {
    window.state_mut().app.view_at -= Duration::from_secs(2);
    window.run_steps(30);
}

fn is_menu_open(window: &Harness<'static, Rustle>) -> bool {
    eframe::egui::Popup::is_any_open(&window.ctx)
}

#[test]
fn nothing_behind_the_stage_can_be_used() {
    let mut window = window();
    window.run_steps(6);
    act(&mut window, Action::PlayPage(Source::Liked, Some(0)));
    until(&mut window, "a song plays", |app| app.playing);
    window.run_steps(30);
    // It has the keyboard when the stage comes to lie on it.
    window.get_by_label("Start the DJ").focus();
    window.run_steps(4);
    let hidden = window.ctx.memory(|memory| memory.focused()).unwrap();
    act(&mut window, Action::Dj);
    until(&mut window, "he has songs", |app| app.on_stage().len() == 5);
    window.run_steps(60);
    assert!(window.state().app.dj.swoosh.is_open());
    assert_ne!(window.ctx.memory(|memory| memory.focused()), Some(hidden), "nobody sees that button any more");
    window.get_by_label("Lyrics").focus();
    for _ in 0..30 {
        window.key_press(Key::Tab);
        window.run_steps(2);
        let id = window.ctx.memory(|memory| memory.focused());
        assert_ne!(id, Some(hidden), "the keyboard has gone behind the stage");
    }
    // The songs that come next are behind it, too, and have no menu there.
    let next = window.state().app.queue.upcoming().next().unwrap();
    let label = format!("Next: {}, {}", next.name, next.artist_line());
    let at = window.get_all_by_label(&label).next().unwrap().rect().center();
    click_with(&mut window, at, PointerButton::Secondary);
    window.run_steps(6);
    assert!(!is_menu_open(&window), "{at}");
}

#[test]
fn a_song_that_is_dropped_on_the_stage_is_not_added_to_a_hidden_playlist() {
    let mut window = window();
    window.run_steps(6);
    let target = window.get_all_by_label("Kitchen dancing").next().unwrap().rect().center();
    act(&mut window, Action::Dj);
    until(&mut window, "he has songs", |app| app.on_stage().len() == 5);
    window.run_steps(60);
    let name = window.state().app.on_stage()[1].0.name.clone();
    let on_stage = |at: &Pos2| (300.0..960.0).contains(&at.x) && (60.0..730.0).contains(&at.y);
    let place = |shape: &eframe::egui::epaint::ClippedShape| match &shape.shape {
        Shape::Text(text) if text.galley.text() == &*name => Some(text.visual_bounding_rect().center()),
        _ => None,
    };
    let from = window.output().shapes.iter().filter_map(place).find(on_stage).expect("a song on the stage");
    let before: Vec<u32> = window.state().app.playlists.iter().map(|playlist| playlist.total).collect();
    drag(&mut window, from, target, "dropped-on-the-stage");
    let after: Vec<u32> = window.state().app.playlists.iter().map(|playlist| playlist.total).collect();
    assert!(before == after && window.state().app.dialog.is_none());
}

#[test]
fn back_closes_the_stage_first() {
    let mut window = window();
    window.run_steps(6);
    act(&mut window, Action::Open(View::Albums));
    act(&mut window, Action::Dj);
    window.key_press_modifiers(Modifiers::ALT, Key::ArrowLeft);
    window.run_steps(6);
    let app = &window.state().app;
    assert!(!app.dj.swoosh.is_open() && *app.view() == View::Albums);
    window.key_press_modifiers(Modifiers::ALT, Key::ArrowLeft);
    window.run_steps(6);
    assert_eq!(*window.state().app.view(), View::Home);

    // The button for the queue leads there, also from the stage and from lyrics behind it.
    act(&mut window, Action::Lyrics(true));
    act(&mut window, Action::Open(View::Lyrics));
    act(&mut window, Action::Dj);
    act(&mut window, Action::TogglePanel);
    let app = &window.state().app;
    assert!(!app.dj.swoosh.is_open() && app.is_panel_open() && *app.view() == View::Home);
}

#[test]
fn the_arrows_bring_a_list_along() {
    let mut window = window();
    window.run_steps(4);
    act(&mut window, Action::Open(View::Page(Source::Liked)));
    arrive(&mut window);
    window.get_by_label("Play all").focus();
    window.run_steps(4);
    for step in 0..24 {
        window.key_press(Key::ArrowDown);
        window.run_steps(24);
        let place = focused(&window).expect("something has the keyboard");
        let is_in_sight = place.top() > 50.0 && place.bottom() < 736.0;
        assert!(is_in_sight, "after {step} steps the keyboard is at {place:?}");
    }
}

#[test]
fn the_keyboard_goes_through_all_of_home_and_back_to_the_top() {
    let mut window = window();
    window.run_steps(4);
    arrive(&mut window);
    window.get_by_label("Start the DJ").focus();
    window.run_steps(4);
    let radio = format!("{} radio", window.state().app.discoveries.seeds[0].name);
    let mut is_there = false;
    for _ in 0..60 {
        window.key_press(Key::Tab);
        window.run_steps(12);
        let Some(place) = focused(&window) else { continue };
        is_there |= window.query_all_by_label(&radio).any(|card| card.rect() == place);
    }
    assert!(is_there, "the keyboard never came to the radios");

    // The head of a page is faded while it is scrolled away. It has to come back.
    act(&mut window, Action::Open(View::Page(Source::Liked)));
    arrive(&mut window);
    wheel(&mut window, 180.0);
    window.get_by_label("Play all").focus();
    window.run_steps(60);
    let at = window.get_by_label("Play all").rect();
    assert!(at.top() > 180.0, "{at:?} is where it has faded");
}

#[test]
fn a_menu_closes_after_a_choice_with_the_keyboard() {
    let mut window = window();
    window.run_steps(4);
    let list = window.state().app.playlists[0].clone();
    act(&mut window, Action::Open(View::Page(Source::Item(list.uri))));
    arrive(&mut window);
    let songs = |window: &Harness<'static, Rustle>| window.state().app.pages[&Source::Item(list.uri)].tracks.len();
    let before = songs(&window);
    let name = window.state().app.pages[&Source::Item(list.uri)].tracks[1].name.clone();
    window.get_all_by_label(&format!("More for {name}")).next().unwrap().focus();
    window.run_steps(4);
    window.key_press(Key::Enter);
    window.run_steps(20);
    assert!(is_menu_open(&window));
    window.get_by_label("Remove from this playlist").focus();
    window.run_steps(4);
    for _ in 0..3 {
        window.key_press(Key::Enter);
        window.run_steps(6);
    }
    assert_eq!(songs(&window), before - 1, "one song, however often it is pressed");

    // One that is beside another menu closes both.
    let name = window.state().app.pages[&Source::Item(list.uri)].tracks[2].name.clone();
    window.get_all_by_label(&format!("More for {name}")).next().unwrap().click();
    window.run_steps(20);
    window.get_by_label("Add to playlist").click();
    window.run_steps(20);
    window.get_by_label("New playlist ...").focus();
    window.run_steps(4);
    window.key_press(Key::Enter);
    window.run_steps(10);
    assert!(!is_menu_open(&window) && window.state().app.dialog.is_some());
}

#[test]
fn a_second_click_presses_nothing_on_the_new_page() {
    let mut window = window();
    window.run_steps(4);
    arrive(&mut window);
    let at = window.get_all_by_label("Discover").last().unwrap().rect().center();
    assert!(at.x > 280.0, "the button on Home, not the entry on the left");
    click_with(&mut window, at, PointerButton::Primary);
    assert_eq!(*window.state().app.view(), View::Discover);
    let id = eframe::egui::Id::unique("opened");
    let shield = window.ctx.read_response(id).expect("something catches the second click");
    assert!(shield.rect.contains(at));
}

#[test]
fn escape_first_leaves_the_line_in_which_somebody_types() {
    let mut window = window();
    window.run_steps(4);
    act(&mut window, Action::Open(View::Settings));
    window.key_press_modifiers(Modifiers::COMMAND, Key::K);
    window.run_steps(4);
    window.key_press(Key::Escape);
    window.run_steps(4);
    assert_eq!(*window.state().app.view(), View::Settings, "only the line was left");
    window.key_press(Key::Escape);
    window.run_steps(4);
    assert_ne!(*window.state().app.view(), View::Settings);

    // Looking for something from lyrics on the whole screen shows where to type.
    act(&mut window, Action::Lyrics(true));
    act(&mut window, Action::Open(View::Lyrics));
    act(&mut window, Action::Immerse(true));
    window.key_press_modifiers(Modifiers::COMMAND, Key::K);
    window.run_steps(60);
    let line = window.ctx.memory(|memory| memory.has_focus(eframe::egui::Id::unique("search")));
    assert!(line && !window.state().app.immersed);
}

#[test]
fn bars_move_with_the_arrows() {
    let mut window = window();
    window.run_steps(4);
    let before = window.state().app.volume;
    window.get_by_label("Volume").focus();
    window.run_steps(4);
    window.key_press(Key::ArrowLeft);
    window.run_steps(4);
    assert!((window.state().app.volume - (before - 0.05)).abs() < 0.001);
    window.key_press(Key::ArrowRight);
    window.run_steps(4);
    assert!((window.state().app.volume - before).abs() < 0.001);
}

#[test]
fn a_song_dropped_on_the_panel_stays_where_it_was() {
    let mut window = window();
    window.set_size(vec2(1000.0, 700.0));
    window.run_steps(4);
    let source = Source::Item(window.state().app.playlists[0].uri);
    act(&mut window, Action::Open(View::Page(source.clone())));
    act(&mut window, Action::TogglePanel);
    arrive(&mut window);
    assert!(window.state().app.is_panel_open());
    let songs = |window: &Harness<'static, Rustle>| -> Vec<_> {
        window.state().app.pages[&source].tracks.iter().map(|track| track.uri).collect()
    };
    let before = songs(&window);
    let (from, to) = (pos2(480.0, 340.0), pos2(850.0, 500.0));
    drag(&mut window, from, to, "dropped-on-the-panel");
    assert_eq!(songs(&window), before);
    // It would have moved beside the panel.
    drag(&mut window, from, pos2(480.0, 500.0), "dropped-on-the-page");
    assert_ne!(songs(&window), before);
}

#[test]
fn a_song_is_taken_out_of_the_queue_with_the_keyboard() {
    let mut window = window();
    window.run_steps(4);
    act(&mut window, Action::PlayPage(Source::Liked, Some(0)));
    let song = window.state().app.pages[&Source::Liked].tracks[5].clone();
    act(&mut window, Action::Add(song));
    window.run_steps(60);
    window.get_by_label("Remove from queue").focus();
    window.run_steps(6);
    window.key_press(Key::Enter);
    window.run_steps(6);
    assert_eq!(window.state().app.queue.added().len(), 0);
}
