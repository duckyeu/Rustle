//! The listener's own page, and how the picture on it is changed.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{DroppedFile, HoveredFile, MouseWheelSource, MouseWheelUnit, Rect, TouchPhase};
use rustle_core::Image;
use rustle_spotify::{Account, Cover};

use super::*;
use crate::flight;

const AVATAR: Pos2 = pos2(1246.0, 28.0);

/// A file that was let go above the window.
#[derive(Debug)]
struct Dropped(PathBuf);

impl DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|error| error.to_string())
    }
}

/// A photo that shows which way is up: a light sky, a sun on the left, and dark hills.
fn photo(name: &str) -> PathBuf {
    const WIDE: usize = 600;
    const TALL: usize = 400;
    let mut file = b"BM".to_vec();
    for number in [54 + 3 * WIDE * TALL, 0, 54, 40, WIDE, TALL, 1 | 24 << 16, 0, 3 * WIDE * TALL, 0, 0, 0, 0] {
        file.extend((number as u32).to_le_bytes());
    }
    // The lowest row comes first, and blue before green and red.
    for y in (0..TALL).rev() {
        for x in 0..WIDE {
            let is_sun = (x as f32 - 170.0).hypot(y as f32 - 130.0) < 60.0;
            let hill = 270.0 + 40.0 * (x as f32 * 0.012).sin();
            file.extend(match () {
                () if is_sun => [120, 220, 255],
                () if y as f32 > hill => [60, 70 + (y / 8) as u8, 40],
                () => [230 - (y / 4) as u8, 180, 120 + (x / 8) as u8],
            });
        }
    }
    let path = std::env::temp_dir().join(format!("rustle-{name}-{}.bmp", std::process::id()));
    std::fs::write(&path, file).unwrap();
    path
}

fn images(window: &Harness<'static, Rustle>) -> Arc<[Image]> {
    window.state().app.profile.as_ref().unwrap().images.clone()
}

fn open_page(window: &mut Harness<'static, Rustle>) {
    window.get_by_label("Your profile").click();
    window.run_steps(4);
    assert_eq!(*window.state().app.view(), View::Profile);
}

fn open_chooser(window: &mut Harness<'static, Rustle>) {
    window.state_mut().app.act(Action::ChooseFace, 0.0, 0.8);
    until(window, "the icons are drawn", |app| app.chooser.as_ref().is_some_and(|chooser| chooser.is_drawn()));
}

#[test]
fn the_picture_at_the_top_leads_to_the_profile() {
    let mut window = window();
    window.run_steps(4);
    settled(&mut window, "profile-before");
    window.get_by_label("Your profile").click();
    film(&mut window, "profile-opens", 6, 5);
    assert_eq!(*window.state().app.view(), View::Profile);
    settled(&mut window, "profile");
    for label in ["Change picture", "All statistics", "Share your profile", "More for your account"] {
        window.get_by_label(label);
    }
    let art = window.get_by_label("Change your picture").rect();
    window.event(Event::PointerMoved(art.center()));
    settled(&mut window, "profile-over-picture");
    wheel(&mut window, 520.0);
    settled(&mut window, "profile-middle");
    wheel(&mut window, 2400.0);
    settled(&mut window, "profile-end");

    // Once more on the picture leads back, like for the settings.
    click_with(&mut window, AVATAR, PointerButton::Primary);
    assert_eq!(*window.state().app.view(), View::Home);
    film(&mut window, "profile-closes", 3, 6);
    open_page(&mut window);
    window.key_press(Key::Escape);
    window.run_steps(4);
    assert_eq!(*window.state().app.view(), View::Home);
}

#[test]
fn the_picture_turns_around_in_the_air() {
    let mut window = window();
    window.run_steps(4);
    let far = |a: Rect, b: Rect| a.center().distance(b.center());
    click_with(&mut window, AVATAR, PointerButton::Primary);
    let before = flight::face_in_air(&window.ctx).expect("it flies to the page");
    click_with(&mut window, AVATAR, PointerButton::Primary);
    let after = flight::face_in_air(&window.ctx).expect("it flies back");
    // From the page it would come from the other side of the window.
    assert!(far(before, after) < 250.0, "no jump: {before} {after}");
    window.run_steps(60);

    // What was scrolled away does not come back only to fly.
    open_page(&mut window);
    window.run_steps(60);
    window.event(Event::PointerMoved(pos2(600.0, 400.0)));
    wheel(&mut window, 900.0);
    window.run_steps(60);
    click_with(&mut window, AVATAR, PointerButton::Primary);
    assert_eq!(*window.state().app.view(), View::Home);
    assert!(flight::face_in_air(&window.ctx).is_none());
}

#[test]
fn bright_pictures_and_fixed_ones_leave_the_words_readable() {
    let mut window = window();
    window.set_size(vec2(860.0, 560.0));
    window.run_steps(4);
    let white = Cover { width: 64, height: 64, rgba: vec![255; 4 * 64 * 64].into() };
    window.state().app.post().send(Msg::News(News::Cover("demo:white".into(), Some(white))));
    let News::Profile(Ok(mut profile)) = crate::demo::profile() else { panic!("the demo has a profile") };
    profile.images = [Image { url: "demo:white".into(), width: 0 }].into();
    profile.is_fixed = true;
    window.state().app.post().send(Msg::News(News::Profile(Ok(profile))));
    window.run_steps(4);
    open_page(&mut window);
    window.state_mut().app.profile.as_mut().unwrap().is_fixed = true;
    settled(&mut window, "profile-white");
}

#[test]
fn the_profile_fits_small_and_wide_windows() {
    for (name, wide, tall) in [("small", 860.0, 560.0), ("wide", 2560.0, 1300.0)] {
        let mut window = window();
        window.set_size(vec2(wide, tall));
        window.run_steps(4);
        open_page(&mut window);
        settled(&mut window, &format!("profile-{name}"));
        window.state_mut().app.profile.as_mut().unwrap().name = "Somebody with a remarkably long name".into();
        open_chooser(&mut window);
        settled(&mut window, &format!("chooser-{name}"));
    }
}

#[test]
fn a_right_click_on_the_picture_offers_more() {
    let mut window = window();
    window.run_steps(4);
    click_with(&mut window, AVATAR, PointerButton::Secondary);
    settled(&mut window, "profile-menu");
    window.get_by_label("Settings");
    window.get_by_label("Sign out");
    window.get_by_label("Change picture ...").click();
    window.run_steps(4);
    assert!(window.state().app.chooser.is_some());
    // Escape closes the window, and nothing has changed.
    let before = images(&window);
    window.key_press(Key::Escape);
    window.run_steps(4);
    assert!(window.state().app.chooser.is_none() && images(&window) == before);
}

#[test]
fn one_of_the_icons_becomes_the_picture() {
    let mut window = window();
    window.run_steps(4);
    open_page(&mut window);
    settled(&mut window, "before-chooser");
    window.get_by_label("Change picture").click();
    film(&mut window, "chooser-opens", 6, 4);
    until(&mut window, "the icons are drawn", |app| app.chooser.as_ref().unwrap().is_drawn());
    settled(&mut window, "chooser");
    let before = images(&window);
    window.get_by_label("Owl").click();
    window.run_steps(4);
    settled(&mut window, "chooser-owl");
    window.get_by_label("Lagoon").click();
    film(&mut window, "chooser-wave", 4, 5);
    settled(&mut window, "chooser-lagoon");
    assert_eq!(images(&window), before, "nothing changes before the button is pressed");

    window.get_by_label("Use this picture").click();
    window.run_steps(1);
    until(&mut window, "the picture is on its way", |app| app.face.is_sending());
    let sent = images(&window);
    assert!(sent != before && sent[0].url.starts_with("rustle:portrait/") && window.state().app.chooser.is_none());
    film(&mut window, "face-flies", 6, 5);
    shot(&mut window, "face-sending");
    until(&mut window, "Spotify has it", |app| !app.face.is_sending());
    film(&mut window, "face-taken", 3, 6);
    settled(&mut window, "profile-owl");
    assert!(window.state().app.said.is_some());

    // Spotify hands out the old one for a while, which Rustle knows better.
    window.state().app.post().send(Msg::News(crate::demo::profile()));
    window.run_steps(4);
    assert_eq!(images(&window), sent);

    open_chooser(&mut window);
    window.get_by_label("No picture").click();
    window.run_steps(4);
    settled(&mut window, "chooser-letter");
    window.get_by_label("Remove my picture").click();
    window.run_steps(4);
    assert!(images(&window).is_empty());
    until(&mut window, "the picture is gone", |app| !app.face.is_sending());
    settled(&mut window, "profile-letter");
}

#[test]
fn a_photo_is_dropped_moved_and_turned() {
    let mut window = window();
    window.run_steps(4);
    open_page(&mut window);
    let file = photo("photo");
    let hovered = HoveredFile { path: Some(file.clone()), ..Default::default() };
    window.input_mut().hovered_files.push(hovered);
    settled(&mut window, "photo-above");
    window.input_mut().hovered_files.clear();
    window.input_mut().dropped_files.push(Arc::new(Dropped(file.clone())));
    window.step();
    window.input_mut().dropped_files.clear();
    let is_here = |app: &App| app.chooser.as_ref().is_some_and(|chooser| chooser.photo.is_some());
    until(&mut window, "the photo is open", is_here);
    std::fs::remove_file(&file).unwrap();
    settled(&mut window, "chooser-photo");

    let part =
        |window: &Harness<'static, Rustle>| window.state().app.chooser.as_ref().unwrap().photo.as_ref().unwrap().part();
    let whole = part(&window);
    let face = window.get_by_label_contains("Your photo.").rect();
    window.event(Event::PointerMoved(face.center()));
    window.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 120.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: MouseWheelSource::Wheel,
    });
    window.run_steps(30);
    let closer = part(&window);
    assert!(closer.width() < 0.7 * whole.width(), "the wheel comes closer: {whole:?} {closer:?}");
    drag(&mut window, face.center(), face.center() + vec2(60.0, 30.0), "chooser-photo-moves");
    let moved = part(&window);
    assert!(moved.min.x < closer.min.x && moved.min.y < closer.min.y, "it follows the pointer");
    settled(&mut window, "chooser-photo-closer");

    window.get_by_label("Turn the photo").click();
    window.run_steps(2);
    until(&mut window, "the photo is turned", |app| app.chooser.as_ref().unwrap().reading.is_none());
    film(&mut window, "chooser-turns", 3, 6);
    settled(&mut window, "chooser-photo-turned");
    let turned = part(&window);
    assert!((turned.height() - moved.width()).abs() < 0.01, "the same part, seen from the side");

    // A look at an icon does not lose the photo.
    window.get_by_label("Cassette").click();
    window.run_steps(4);
    settled(&mut window, "chooser-photo-aside");
    window.get_by_label("Back to your photo").click();
    window.run_steps(4);
    assert_eq!(part(&window), turned);

    window.get_by_label("Use this picture").click();
    window.run_steps(2);
    until(&mut window, "the picture is on its way", |app| app.face.is_sending());
    until(&mut window, "Spotify has it", |app| !app.face.is_sending());
    settled(&mut window, "profile-photo");
}

#[test]
fn a_file_that_is_no_picture_is_explained() {
    let mut window = window();
    window.run_steps(4);
    open_chooser(&mut window);
    window.state().app.post().send(Msg::PickedPhoto(Some("no-such-file.png".into())));
    window.run_steps(2);
    until(&mut window, "the file was read", |app| app.chooser.as_ref().unwrap().reading.is_none());
    settled(&mut window, "chooser-trouble");
    // The window stays, for another try.
    assert!(window.state().app.chooser.as_ref().unwrap().photo.is_none());
    window.get_by_label("Cancel").click();
    window.run_steps(4);
    assert!(window.state().app.chooser.is_none());
}

#[test]
fn a_refused_picture_is_taken_back() {
    let mut window = window();
    window.run_steps(4);
    let before = images(&window);
    open_chooser(&mut window);
    window.get_by_label("Rocket").click();
    window.run_steps(2);
    window.get_by_label("Use this picture").click();
    window.run_steps(2);
    until(&mut window, "the picture is on its way", |app| app.face.is_sending());
    let refusal = Err("Spotify does not let you change this.".into());
    window.state().app.post().send(Msg::News(News::Changed(Change::Portrait(None), refusal)));
    window.run_steps(4);
    assert!(images(&window) == before && !window.state().app.face.is_sending());
    settled(&mut window, "face-refused");
}

#[test]
fn a_new_picture_from_elsewhere_waits_until_it_is_here() {
    let mut window = window();
    window.run_steps(4);
    let News::Profile(Ok(mut profile)) = crate::demo::profile() else { panic!("the demo has a profile") };
    profile.images = [Image { url: "demo:12".into(), width: 0 }].into();
    let new = profile.images.clone();
    window.state().app.post().send(Msg::News(News::Profile(Ok(profile))));
    window.run_steps(4);
    assert_eq!(images(&window), new);
    // Without a connection, what is there stays.
    window.state().app.post().send(Msg::News(News::Profile(Err("Spotify could not be reached.".into()))));
    window.run_steps(4);
    assert_eq!(images(&window), new);
    assert!(window.state().app.face.failed.is_some());
}

#[test]
fn rustle_goes_on_without_a_connection() {
    let mut window = window();
    window.run_steps(4);
    let tell = |window: &mut Harness<'static, Rustle>, account: Account| {
        window.state().app.post().send(Msg::News(News::Account(account)));
        window.run_steps(4);
    };
    // The first moment of every start: last time's library is there, the connection is not.
    tell(&mut window, Account::Connecting);
    settled(&mut window, "start-connecting");
    tell(&mut window, Account::Offline("Spotify could not be reached.".into()));
    settled(&mut window, "start-offline");
    assert_eq!(window.state().app.notice.as_deref(), Some("Spotify could not be reached. Rustle keeps trying."));
    open_page(&mut window);
    tell(&mut window, Account::Online);
    assert!(window.state().app.notice.is_none() && !window.state().app.is_cut_off());

    // Without anything from last time.
    tell(&mut window, Account::SignedOut);
    assert!(window.state().app.profile.is_none() && *window.state().app.view() == View::Home);
    settled(&mut window, "start-signed-out");
    tell(&mut window, Account::Connecting);
    assert!(window.state().app.is_filling());
    settled(&mut window, "start-first");
    tell(&mut window, Account::Offline("Spotify could not be reached.".into()));
    settled(&mut window, "start-first-offline");
    window.get_by_label("Try again now");
}
