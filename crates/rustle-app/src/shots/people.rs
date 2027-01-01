//! Following artists and people, their pages, and who can see a playlist.

use std::sync::Arc;

use eframe::egui::Rect;
use rustle_core::{Kind, Uri};
use rustle_spotify::{Audience, Side, Someone, Who};

use super::*;

fn uri(kind: Kind, number: usize) -> Uri {
    Uri::new(kind, &format!("1Demo{number:017}")).unwrap()
}

/// Opens a page and lets it arrive at once: a click would miss what is still gliding in.
fn open(window: &mut Harness<'static, Rustle>, view: View) {
    window.state_mut().app.act(Action::Open(view), 0.0, 0.8);
    window.state_mut().app.view_at -= Duration::from_secs(2);
    window.run_steps(6);
}

fn view(window: &Harness<'static, Rustle>) -> View {
    window.state().app.view().clone()
}

fn person(name: &str) -> Arc<str> {
    name.into()
}

/// Presses something in a menu once the menu has arrived at its place.
fn pick(window: &mut Harness<'static, Rustle>, label: &str) {
    let place = |window: &Harness<'static, Rustle>| -> Rect { window.get_all_by_label(label).last().unwrap().rect() };
    let mut before = place(window);
    loop {
        window.run_steps(6);
        let now = place(window);
        if now == before {
            break;
        }
        before = now;
    }
    click_with(window, before.center(), PointerButton::Primary);
}

fn following(window: &Harness<'static, Rustle>) -> u64 {
    window.state().app.profile.as_ref().and_then(|profile| profile.following).unwrap()
}

#[test]
fn an_artist_is_followed_and_left() {
    let mut window = window();
    window.run_steps(4);
    let who = Who::Artist(uri(Kind::Artist, 0));
    let count = following(&window);
    open(&mut window, View::Page(Source::Item(uri(Kind::Artist, 0))));
    settled(&mut window, "artist-not-followed");
    window.get_by_label("Follow Quillon Vey").click();
    film(&mut window, "artist-follow", 6, 5);
    let app = &window.state().app;
    assert!(app.follows(&who) && following(&window) == count + 1);
    assert_eq!(&*app.said.as_ref().unwrap().0, "You follow Quillon Vey now");
    settled(&mut window, "artist-followed");

    // The profile shows it at once.
    open(&mut window, View::Profile);
    window.get_by_label("9 following");
    open(&mut window, View::Page(Source::Item(uri(Kind::Artist, 0))));
    window.get_by_label("Unfollow Quillon Vey").click();
    window.run_steps(6);
    assert!(!window.state().app.follows(&who) && following(&window) == count);
    window.get_by_label("Follow Quillon Vey");
}

#[test]
fn followers_and_followed_are_a_click_away() {
    let mut window = window();
    window.run_steps(4);
    window.get_by_label("Your profile").click();
    window.run_steps(6);
    window.get_by_label("12 followers").click();
    window.run_steps(4);
    assert_eq!(view(&window), View::Circle(None, Side::Followers));
    film(&mut window, "followers-come", 3, 5);
    settled(&mut window, "followers");
    window.get_by_label("Following list").click();
    window.run_steps(4);
    assert_eq!(view(&window), View::Circle(None, Side::Following));
    settled(&mut window, "following");

    // Whoever is left stays there for a moment, so that a slip can be undone.
    window.get_by_label("Unfollow Mira Oskarl").click();
    window.run_steps(4);
    let who = Who::Artist(uri(Kind::Artist, 2));
    assert!(!window.state().app.follows(&who));
    settled(&mut window, "following-left");
    window.get_by_label("Follow Mira Oskarl").click();
    window.run_steps(4);
    assert!(window.state().app.follows(&who));

    window.get_by_label("Artists in this list").click();
    window.run_steps(6);
    assert!(window.query_by_label("Unfollow Ambrose Vale").is_none());
    window.get_by_label("People in this list").click();
    window.run_steps(6);
    assert!(window.query_by_label("Unfollow Mira Oskarl").is_none());
    settled(&mut window, "following-people");
    window.get_by_label("Ambrose Vale").click();
    window.run_steps(6);
    assert_eq!(view(&window), View::Person(person("person3")));
    settled(&mut window, "person-followed");
    window.get_by_label("8 following").click();
    window.run_steps(6);
    assert_eq!(view(&window), View::Circle(Some(person("person3")), Side::Following));
    settled(&mut window, "person-following");
    // Both lists of somebody are one step, and Escape leads back.
    window.get_by_label("Followers list").click();
    window.run_steps(6);
    window.key_press(Key::Escape);
    window.run_steps(6);
    assert_eq!(view(&window), View::Person(person("person3")));

    // The lists of the listener are in the menu of the picture as well.
    let face = window.get_by_label("Your profile").rect();
    click_with(&mut window, face.center(), PointerButton::Secondary);
    settled(&mut window, "face-menu");
    pick(&mut window, "Your followers");
    assert_eq!(view(&window), View::Circle(None, Side::Followers));
}

#[test]
fn other_people_can_be_followed_on_their_page() {
    let mut window = window();
    window.run_steps(4);
    let count = following(&window);
    open(&mut window, View::Person(person("person2")));
    settled(&mut window, "person");
    window.get_by_label("6 followers");
    window.get_by_label("Follow Mira").click();
    window.run_steps(6);
    window.get_by_label("7 followers");
    assert_eq!(following(&window), count + 1);
    window.get_by_label("Share this profile").click();
    settled(&mut window, "person-share");
    pick(&mut window, "Copy link");
    assert_eq!(&*window.state().app.said.as_ref().unwrap().0, "Link copied");

    // Refused: everything is as it was before.
    let refused = News::Changed(Change::Follow(Who::Person(person("person2")), true), Err("Try again.".into()));
    window.state().app.post().send(Msg::News(refused));
    window.run_steps(4);
    window.get_by_label("6 followers");
    window.get_by_label("Follow Mira");
    assert_eq!(following(&window), count);

    open(&mut window, View::Person(person("person10")));
    settled(&mut window, "person-quiet");
    open(&mut window, View::Person(person("nobody")));
    settled(&mut window, "person-unknown");
    window.get_by_label("Try again");
    open(&mut window, View::Circle(Some(person("person10")), Side::Followers));
    settled(&mut window, "nobody-here");
}

#[test]
fn a_very_long_list_only_costs_what_is_on_screen() {
    let mut window = window();
    window.run_steps(4);
    open(&mut window, View::Circle(Some(person("person6")), Side::Followers));
    settled(&mut window, "long-list");
    let shown = |window: &Harness<'static, Rustle>| {
        window.get_all_by(|node| node.label().is_some_and(|label| label.starts_with("Follow "))).count()
    };
    assert!((5..30).contains(&shown(&window)), "{}", shown(&window));
    wheel(&mut window, 9000.0);
    settled(&mut window, "long-list-further");
    assert!((5..30).contains(&shown(&window)), "{}", shown(&window));
    wheel(&mut window, -20_000.0);
    let fields = window.get_all_by_role(eframe::egui::accesskit::Role::TextInput);
    let field = fields.map(|field| field.rect()).find(|field| field.left() > 280.0 && field.top() > 100.0).unwrap();
    click_with(&mut window, field.center(), PointerButton::Primary);
    name_it(&mut window, "ziya 4");
    window.run_steps(6);
    settled(&mut window, "long-list-found");
    window.get_by_label("Follow Ziya 4");
    assert!(shown(&window) < 14, "{}", shown(&window));
    window.event(Event::Text("nobody".into()));
    settled(&mut window, "long-list-nobody");
    assert_eq!(window.query_all_by_label_contains("Follow Ziya").count(), 0);
}

/// The second click of a double click lands on the new page. Nobody should be left by that.
#[test]
fn a_double_click_on_somebody_only_opens_their_page() {
    let mut window = window();
    window.run_steps(4);
    let (friend, artist) = (Who::Person(person("person3")), Who::Artist(uri(Kind::Artist, 2)));
    // Both pages are known already, so they are complete at once.
    open(&mut window, View::Person(person("person3")));
    let button = window.get_by_label("Unfollow Ambrose Vale").rect().center();
    open(&mut window, View::Page(Source::Item(uri(Kind::Artist, 2))));
    let play = window.get_by_label("Play all").rect().center();
    let twice = |window: &mut Harness<'static, Rustle>, label: &str, at: Pos2| {
        let tile = window.get_by_label(label).rect();
        assert!(tile.contains(at), "{label} is at {tile:?}, not below {at:?}");
        // Some click three times, and nobody holds the mouse still.
        for shake in [vec2(0.0, 0.0), vec2(3.0, -2.0), vec2(-4.0, 1.0)] {
            click_with(window, at + shake, PointerButton::Primary);
        }
        window.run_steps(6);
    };
    open(&mut window, View::Circle(None, Side::Following));
    window.get_by_label("People in this list").click();
    window.run_steps(6);
    twice(&mut window, "Ambrose Vale", button);
    assert_eq!(view(&window), View::Person(person("person3")));
    assert!(window.state().app.follows(&friend), "and still follows them");

    open(&mut window, View::Circle(None, Side::Following));
    window.get_by_label("Artists in this list").click();
    window.run_steps(6);
    let first = window.get_by_label("Mira Oskarl").rect();
    let at = pos2(play.x, first.center().y);
    twice(&mut window, "Mira Oskarl", at);
    assert_eq!(view(&window), View::Page(Source::Item(uri(Kind::Artist, 2))));
    assert!(window.state().app.follows(&artist));
    until(&mut window, "the artist plays, like after a double click on a card", |app| app.playing);
}

/// What was typed into a field that is gone does not hide anybody.
#[test]
fn a_search_ends_with_its_field() {
    let mut window = window();
    window.run_steps(4);
    let more: Vec<Someone> = match crate::demo::circle(None, Side::Followers) {
        News::Circle(_, _, Ok(list)) => {
            list.into_iter().filter(|one| one.who != Who::Person(person("person3"))).collect()
        }
        _ => unreachable!(),
    };
    more.iter().for_each(|one| window.state_mut().app.act(Action::Follow(one.clone()), 0.0, 0.8));
    open(&mut window, View::Circle(None, Side::Following));
    let field = |window: &Harness<'static, Rustle>| {
        let fields = window.get_all_by_role(eframe::egui::accesskit::Role::TextInput);
        fields.map(|field| field.rect()).find(|field| field.left() > 280.0 && field.top() > 100.0)
    };
    let place = field(&window).expect("with so many there is a field");
    click_with(&mut window, place.center(), PointerButton::Primary);
    name_it(&mut window, "nobody");
    window.run_steps(6);
    assert!(window.query_by_label("Mira Oskarl").is_none());
    more.iter().for_each(|one| window.state_mut().app.act(Action::Follow(one.clone()), 0.0, 0.8));
    window.state().app.post().send(Msg::News(crate::demo::circle(None, Side::Following)));
    window.run_steps(10);
    assert!(field(&window).is_none());
    window.get_by_label("Mira Oskarl");
}

#[test]
fn who_can_see_a_playlist_is_chosen() {
    let mut window = window();
    window.run_steps(4);
    let list = uri(Kind::Playlist, 0);
    let audience = |window: &Harness<'static, Rustle>| {
        let app = &window.state().app;
        app.audience(app.playlist(list).unwrap())
    };
    open(&mut window, View::Page(Source::Item(list)));
    assert_eq!(audience(&window), Some(Audience::Public));
    window.get_by_label("Who can see it").click();
    settled(&mut window, "audience-menu");
    pick(&mut window, "Private");
    // It only counts once Spotify has done it.
    assert!(window.state().app.is_showing(list) && audience(&window) == Some(Audience::Public));
    film(&mut window, "audience-changes", 2, 6);
    until(&mut window, "Spotify has done it", |app| !app.is_showing(list));
    assert_eq!(audience(&window), Some(Audience::Private));
    settled(&mut window, "playlist-private");
    window.get_by_label("Share").click();
    window.run_steps(4);
    pick(&mut window, "Copy link");
    assert!(window.state().app.said.as_ref().unwrap().0.contains("only you can open"));

    // The same in the library, with a right click. The button on the page has the same name.
    let row = window.get_all_by_label("Rain on tin").next().unwrap().rect();
    click_with(&mut window, row.center(), PointerButton::Secondary);
    window.run_steps(30);
    let entries = window.get_all_by_label("Who can see it");
    let entry = entries.map(|entry| entry.rect()).max_by(|a, b| a.width().total_cmp(&b.width())).unwrap();
    click_with(&mut window, entry.center(), PointerButton::Primary);
    settled(&mut window, "audience-in-library");
    pick(&mut window, "Public, on your profile");
    until(&mut window, "Spotify has done it", |app| !app.is_showing(list));
    assert_eq!(audience(&window), Some(Audience::Profile));
    let app = &window.state().app;
    assert!(app.profile.as_ref().unwrap().playlists.iter().any(|listed| listed.uri == list));

    // What Spotify refuses did not happen.
    let refused = News::Changed(Change::Show { playlist: list, to: Audience::Private }, Err("Try again.".into()));
    window.state().app.post().send(Msg::News(refused));
    window.run_steps(4);
    assert_eq!(audience(&window), Some(Audience::Profile));
}

#[test]
fn a_new_playlist_can_be_private_from_the_start() {
    let mut window = window();
    window.run_steps(4);
    for (name, is_private) in [("Secret", true), ("Open", false)] {
        window.get_by_label("New playlist").click();
        name_it(&mut window, name);
        if is_private {
            window.get_by_label("Private playlist").click();
            window.run_steps(4);
            settled(&mut window, "new-private-playlist");
        }
        window.get_by_label("Create").click();
        window.run_steps(6);
        let app = &window.state().app;
        let list = &app.playlists[0];
        assert_eq!(&*list.name, name);
        assert_eq!(app.audience(list), Some(if is_private { Audience::Private } else { Audience::Public }));
        if is_private {
            settled(&mut window, "private-from-the-start");
        }
    }
}

#[test]
fn cards_offer_more_with_a_right_click() {
    let mut window = window();
    window.run_steps(4);
    open(&mut window, View::Page(Source::Item(uri(Kind::Artist, 0))));
    let card = |window: &mut Harness<'static, Rustle>, name: &str| {
        let place = window.get_all_by_label(name).last().unwrap().rect();
        click_with(window, place.center() - vec2(0.0, 40.0), PointerButton::Secondary);
    };
    // Other artists stand below the songs.
    wheel(&mut window, 4000.0);
    settled(&mut window, "artist-end");
    card(&mut window, "Tin Harbour");
    settled(&mut window, "artist-card-menu");
    window.get_by_label("All songs");
    pick(&mut window, "Unfollow");
    assert!(!window.state().app.follows(&Who::Artist(uri(Kind::Artist, 3))));

    open(&mut window, View::Albums);
    let album = crate::demo::track(240).album;
    assert!(window.state().app.is_saved(album.uri.unwrap()));
    card(&mut window, &album.name);
    settled(&mut window, "album-card-menu");
    pick(&mut window, "Remove from your albums");
    assert!(!window.state().app.is_saved(album.uri.unwrap()));

    // A right click on a tile, too.
    open(&mut window, View::Circle(None, Side::Followers));
    let place = window.get_by_label("Mira").rect();
    click_with(&mut window, place.left_center() + vec2(90.0, 0.0), PointerButton::Secondary);
    settled(&mut window, "tile-menu");
    pick(&mut window, "Follow");
    assert!(window.state().app.follows(&Who::Person(person("person2"))));
}

#[test]
fn everything_that_opens_a_page_has_a_menu() {
    let mut window = window();
    window.run_steps(4);
    let menu_on = |window: &mut Harness<'static, Rustle>, label: &str| {
        let place = window.get_all_by_label(label).next().unwrap().rect();
        click_with(window, place.center(), PointerButton::Secondary);
        window.run_steps(6);
    };
    open(&mut window, View::Home);
    menu_on(&mut window, "Open Liked songs");
    window.get_by_label("Open the page");
    window.key_press(Key::Escape);
    window.run_steps(6);
    menu_on(&mut window, "Open Kitchen dancing");
    settled(&mut window, "home-tile-menu");
    window.get_by_label("Who can see it");
    window.key_press(Key::Escape);
    window.run_steps(6);

    open(&mut window, View::Page(Source::Search("lanterns".into())));
    settled(&mut window, "search-artists");
    let app = &window.state().app;
    let found = app.pages[&Source::Search("lanterns".into())].tracks[0].artists[0].name.clone();
    menu_on(&mut window, &format!("Artist {found}"));
    settled(&mut window, "search-artist-menu");
    let count = following(&window);
    let is_new = window.query_by_label("Follow").is_some();
    pick(&mut window, if is_new { "Follow" } else { "Unfollow" });
    assert_eq!(following(&window), if is_new { count + 1 } else { count - 1 });
}

#[test]
fn people_fit_small_windows_and_stay_still() {
    let mut window = window();
    window.set_size(vec2(860.0, 560.0));
    window.state_mut().app.act(Action::Animations(false), 0.0, 0.8);
    window.run_steps(4);
    for (name, view) in [
        ("small-following", View::Circle(None, Side::Following)),
        ("small-long-list", View::Circle(Some(person("person6")), Side::Followers)),
        ("small-person", View::Person(person("person11"))),
        ("small-artist", View::Page(Source::Item(uri(Kind::Artist, 0)))),
        ("small-playlist", View::Page(Source::Item(uri(Kind::Playlist, 2)))),
    ] {
        open(&mut window, view);
        settled(&mut window, name);
    }
    window.get_by_label("Who can see it").click();
    settled(&mut window, "small-audience");
    window.key_press(Key::Escape);
    window.run_steps(4);
    window.get_by_label("New playlist").click();
    settled(&mut window, "small-new-playlist");
}
