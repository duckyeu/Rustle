//! The listener's own profile, and how it gets another picture.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustle_avatars::{FIGURES, PALETTES};
use rustle_core::Image;
use rustle_spotify::{Change, Cover, Library, News, PORTRAIT_SIDE, Profile, read_picture};
use rustle_win::pick::pick_picture;
use serde::{Deserialize, Serialize};

use super::{App, CoverState, Msg, View, now, picture};
use crate::chooser::{Chooser, Photo};
use crate::{demo, flight};

/// For so many seconds after a change, Spotify may answer with any picture, or with none.
const SETTLES: i64 = 10 * 60;
/// For so many seconds its answers may still have an earlier picture.
const LONGEST: i64 = 3 * 86_400;
/// A profile that was read this lately is not read again when its page opens.
const FRESH: Duration = Duration::from_secs(20);
/// Spotify needs a moment before its answers can tell what became of a change.
const CHECK_AFTER: Duration = Duration::from_secs(5);

/// Something that can become the listener's picture.
#[derive(Debug, Clone)]
pub enum Portrait {
    Figure {
        figure: usize,
        palette: usize,
    },
    /// A square part of a photo: its upper left corner and its side, in pixels.
    Photo {
        photo: Cover,
        left: f32,
        top: f32,
        side: f32,
    },
}

impl Portrait {
    /// Takes a moment, so not for the thread that draws.
    fn paint(self) -> Option<Cover> {
        match self {
            Self::Figure { figure, palette } => {
                let rgba = FIGURES[figure].draw(PORTRAIT_SIDE as usize).colored(&PALETTES[palette]);
                Some(Cover { width: PORTRAIT_SIDE, height: PORTRAIT_SIDE, rgba: rgba.into() })
            }
            Self::Photo { photo, left, top, side } => photo.square(left, top, side),
        }
    }
}

/// What tells a picture apart, also if Spotify hands it out in another size or from another
/// server. Empty if there is none.
fn name_of(images: &[Image]) -> Arc<str> {
    let address = images.first().map_or("", |image| &image.url);
    let name = address.rsplit('/').next().unwrap_or_default();
    name.get(name.len().saturating_sub(24)..).unwrap_or(name).into()
}

/// A picture that was changed in Rustle. Spotify's answers do not keep up with that.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Swap {
    /// The names of the pictures before it.
    old: Vec<Arc<str>>,
    /// Those of the pictures that have come up in answers since then.
    seen: Vec<Arc<str>>,
    /// In seconds since 1970.
    at: i64,
}

impl Swap {
    /// Whatever was shown or came up before a change is old from then on.
    pub fn new(last: Option<&Self>, shown: &[Image], now: i64) -> Self {
        let known = last.into_iter().flat_map(|last| last.old.iter().chain(&last.seen)).cloned();
        Self { old: known.chain([name_of(shown)]).collect(), seen: Vec::new(), at: now }
    }

    fn is_over(&self, now: i64) -> bool {
        // The clock may have been wrong, too.
        (now - self.at).abs() > LONGEST
    }

    /// Whether the pictures in an answer of Spotify can be newer than the change.
    fn believes(&mut self, images: &[Image], now: i64) -> bool {
        let name = name_of(images);
        if self.old.contains(&name) {
            return false;
        }
        if !self.seen.contains(&name) {
            self.seen.push(name);
        }
        now - self.at > SETTLES
    }
}

#[derive(Default)]
pub struct Face {
    pub(super) swap: Option<Swap>,
    /// What to go back to if Spotify refuses the change that is on its way.
    undo: Option<(Option<Swap>, Arc<[Image]>)>,
    /// Another picture from Spotify, which is shown as soon as it is here.
    next: Option<Arc<[Image]>>,
    /// When to see what became of a change that Spotify has not confirmed.
    check_at: Option<Instant>,
    /// When Spotify took the last change.
    pub taken_at: Option<Instant>,
    /// Why the profile could not be read.
    pub failed: Option<Arc<str>>,
    read_at: Option<Instant>,
    /// The visit to the page for which it was read last.
    visit: Option<Instant>,
}

impl Face {
    pub(super) fn new(swap: Option<Swap>) -> Self {
        Self { swap, ..Self::default() }
    }

    /// A new picture is on its way to Spotify.
    pub fn is_sending(&self) -> bool {
        self.undo.is_some()
    }
}

impl App {
    /// Reads the profile again whenever its page opens: it may have changed on the phone.
    pub(super) fn keep_profile(&mut self) {
        if self.is_due(self.face.check_at) {
            self.face.check_at = None;
            self.read_profile();
        }
        if *self.view() != View::Profile || self.face.visit == Some(self.view_at) {
            return;
        }
        self.face.visit = Some(self.view_at);
        if self.face.read_at.is_none_or(|at| at.elapsed() > FRESH) {
            self.read_profile();
        }
    }

    pub(super) fn read_profile(&mut self) {
        self.face.failed = None;
        if self.is_demo {
            self.news(demo::profile());
        } else {
            self.ask(Library::profile);
        }
    }

    pub(super) fn take_profile(&mut self, answer: Result<Profile, Arc<str>>) {
        self.face.read_at = Some(Instant::now());
        self.face.failed = answer.as_ref().err().cloned();
        let Ok(mut profile) = answer else { return };
        self.learn_from(&mut profile);
        self.face.next = None;
        self.face.swap.take_if(|swap| swap.is_over(now()));
        let is_believed = self.face.swap.as_mut().is_none_or(|swap| swap.believes(&profile.images, now()));
        if let Some(shown) = self.profile.as_ref().map(|profile| profile.images.clone()) {
            // The picture on screen stays until the other one can take its place.
            let url = picture(&profile.images, PORTRAIT_SIDE as f32).filter(|_| is_believed);
            let missing = url.filter(|url| !matches!(self.covers.get(url), Some(CoverState::Ready(..))));
            if !is_believed || missing.is_some() && !shown.is_empty() {
                let other = std::mem::replace(&mut profile.images, shown);
                self.face.next = missing.is_some().then_some(other);
            }
            self.profile = Some(profile);
            missing.into_iter().for_each(|url| self.cover(url));
        } else {
            self.profile = Some(profile);
        }
        self.keep_library();
    }

    /// A cover has come, or does not exist. Maybe the listener's picture waits for it.
    pub(super) fn face_arrived(&mut self, url: &Arc<str>, is_ready: bool) {
        let next = self.face.next.take_if(|images| images.iter().any(|image| image.url == *url));
        let (Some(images), Some(profile)) = (next, &mut self.profile) else { return };
        // What was chosen in Rustle is better than a picture that nobody can see.
        if is_ready || self.face.swap.is_none() {
            profile.images = images;
            self.keep_library();
        }
    }

    pub(super) fn open_chooser(&mut self) {
        match &self.profile {
            None => self.say("Your profile is still on its way. Try again in a moment."),
            Some(profile) if profile.is_fixed => self.say("Spotify does not let this account change its picture"),
            Some(_) if self.face.is_sending() => self.say("Your last picture is still on its way to Spotify"),
            Some(_) => self.chooser = Some(Chooser::open(&self.post)),
        }
    }

    pub(super) fn pick_photo(&mut self) {
        // One such window is enough.
        if !std::mem::replace(&mut self.picking, true) {
            let post = self.post.clone();
            pick_picture("Choose a picture of yourself".into(), move |file| post.send(Msg::PickedPhoto(file)));
        }
    }

    /// Opens a photo from this PC in the window where the best part of it is chosen.
    pub(super) fn read_photo(&mut self, file: PathBuf) {
        if self.chooser.is_none() {
            self.open_chooser();
        }
        let Some(chooser) = &mut self.chooser else { return };
        chooser.reading = Some(Instant::now());
        let post = self.post.clone();
        std::thread::spawn(move || {
            let photo = read_picture(&file).map(|picture| Photo::new(post.context(), picture));
            post.send(Msg::Photo(photo));
        });
    }

    /// Turns the photo to the right by a quarter.
    pub(super) fn turn_photo(&mut self) {
        let Some(chooser) = self.chooser.as_mut().filter(|chooser| chooser.reading.is_none()) else { return };
        let Some(photo) = chooser.photo.clone() else { return };
        chooser.reading = Some(Instant::now());
        let post = self.post.clone();
        std::thread::spawn(move || post.send(Msg::Photo(Some(photo.turned(post.context())))));
    }

    /// Makes a picture out of what was chosen. `None` stands for no picture at all.
    pub(super) fn choose_face(&mut self, portrait: Option<Portrait>) {
        let Some(chooser) = &mut self.chooser else { return };
        let Some(portrait) = portrait else { return self.wear(None) };
        chooser.busy = true;
        let post = self.post.clone();
        std::thread::spawn(move || post.send(Msg::Face(portrait.paint())));
    }

    pub(super) fn painted(&mut self, picture: Option<Cover>) {
        // Whoever has closed the window in the meantime does not want it any more.
        let Some(chooser) = self.chooser.as_mut().filter(|chooser| chooser.busy) else { return };
        match picture {
            Some(picture) => self.wear(Some(picture)),
            None => chooser.fail("That did not work with this picture. Try another one."),
        }
    }

    /// Shows the new picture everywhere at once, and sends it to Spotify.
    fn wear(&mut self, picture: Option<Cover>) {
        let Some(profile) = &mut self.profile else { return };
        let time = now();
        let new = picture.map(|picture| (Arc::<str>::from(format!("rustle:portrait/{time}")), picture));
        let after = new.iter().map(|(url, _)| Image { url: url.clone(), width: PORTRAIT_SIDE }).collect();
        let shown = std::mem::replace(&mut profile.images, after);
        let swap = Swap::new(self.face.swap.as_ref(), &shown, time);
        self.face.undo = Some((self.face.swap.replace(swap), shown));
        (self.face.next, self.face.check_at) = (None, None);
        if let Some(from) = self.chooser.take().and_then(|chooser| chooser.place) {
            flight::send_face(&self.post.ctx, from);
        }
        if let Some((url, picture)) = &new {
            self.news(News::Cover(url.clone(), Some(picture.clone())));
            // It was on screen already, so it does not fade in.
            if let Some(CoverState::Ready(_, _, at)) = self.covers.get_mut(url) {
                *at = at.checked_sub(Duration::from_secs(1)).unwrap_or(*at);
            }
        }
        self.change(Change::Portrait(new));
    }

    /// `is_seen` if Spotify has shown the new picture already.
    pub(super) fn face_taken(&mut self, is_picture: bool, is_seen: bool) {
        if self.face.undo.take().is_none() {
            return;
        }
        self.face.taken_at = Some(Instant::now());
        self.say(match (is_picture, is_seen) {
            (true, true) => "Your new picture is saved on Spotify",
            (true, false) => "Spotify has your new picture. It can take a day until everyone sees it.",
            (false, _) => "Your picture is gone",
        });
        self.keep_library();
    }

    pub(super) fn face_refused(&mut self, reason: &str) {
        self.take_back();
        self.say(format!("Your picture stays as it was. {reason}"));
    }

    /// Spotify was told, but nobody knows whether it has listened. Its next answers will tell.
    pub(super) fn face_unclear(&mut self) {
        self.take_back();
        self.face.check_at = Some(Instant::now() + CHECK_AFTER);
        self.say("Spotify did not confirm it. Your picture may have changed all the same.");
    }

    fn take_back(&mut self) {
        if let (Some((swap, shown)), Some(profile)) = (self.face.undo.take(), &mut self.profile) {
            (self.face.swap, profile.images) = (swap, shown);
        }
        self.keep_library();
    }
}

#[cfg(test)]
mod tests {
    use rustle_spotify::Outcome;

    use super::*;

    fn images(url: &str) -> Arc<[Image]> {
        [Image { url: url.into(), width: 0 }].into()
    }

    #[test]
    fn spotify_is_believed_once_it_has_noticed_the_change() {
        let swap = Swap::new(None, &images("old"), 1000);
        let believes = |images: &[Image], after: i64| swap.clone().believes(images, 1000 + after);
        // At first nothing it says counts.
        assert!(!believes(&images("old"), 5) && !believes(&images("new"), 5) && !believes(&[], 5));
        assert!(!believes(&images("old"), 2 * SETTLES), "still the picture from before");
        assert!(believes(&images("new"), 2 * SETTLES) && believes(&[], 2 * SETTLES));
        assert!([2 * LONGEST, -2 * LONGEST].into_iter().all(|after| swap.is_over(1000 + after)));
        assert!(!swap.is_over(1000 + 2 * SETTLES) && !swap.is_over(990), "clocks are not that exact");
    }

    #[test]
    fn earlier_pictures_do_not_come_back() {
        let named = |start: &str, name: char| images(&format!("{start}{}", name.to_string().repeat(24)));
        let spotify = |name: char| named("https://i.scdn.co/image/ab6775700000ee85", name);
        let mut first = Swap::new(None, &spotify('a'), 1000);
        // Spotify has the first new picture already when the second one is chosen.
        assert!(!first.believes(&spotify('b'), 1060));
        let mut second = Swap::new(Some(&first), &images("rustle:portrait/1000"), 2000);
        let mut believes = |images: &[Image]| second.believes(images, 2000 + 2 * SETTLES);
        assert!(!believes(&spotify('a')) && !believes(&spotify('b')));
        assert!(believes(&spotify('c')));
        assert!(!believes(&spotify('b')), "an old answer may come after a newer one");
        assert!(!believes(&named("https://example.com/image/ab67757000003b82", 'a')), "the same one, but smaller");
        // What is not an address at all is no trouble either.
        assert_eq!(&*name_of(&images("ä".repeat(30).as_str())), "ä".repeat(12));
        assert_eq!(&*name_of(&images(&format!("ä{}", "b".repeat(23)))), format!("ä{}", "b".repeat(23)));
    }

    #[test]
    fn an_unclear_answer_is_checked_a_little_later() {
        let folder = std::env::temp_dir().join("rustle-tests-without-files");
        let mut app = App::new(&eframe::egui::Context::default(), folder, true);
        app.news(demo::profile());
        let shown = |app: &App| app.profile.as_ref().unwrap().images.clone();
        let before = shown(&app);
        app.wear(None);
        assert!(app.face.is_sending() && shown(&app).is_empty());
        app.news(News::Changed(Change::Portrait(None), Ok(Outcome::Unclear)));
        assert!(!app.face.is_sending() && shown(&app) == before && app.face.swap.is_none());
        app.face.read_at = None;
        app.receive();
        assert!(app.face.read_at.is_none(), "Spotify needs a moment");
        app.face.check_at = Some(Instant::now());
        app.receive();
        assert!(app.face.read_at.is_some() && app.face.check_at.is_none());
    }

    #[test]
    fn says_no_more_about_a_picture_than_is_known() {
        let folder = std::env::temp_dir().join("rustle-tests-without-files");
        let mut app = App::new(&eframe::egui::Context::default(), folder, true);
        app.news(demo::profile());
        let new = Some(("rustle:portrait/1".into(), Cover { width: 1, height: 1, rgba: [0, 0, 0, 255].into() }));
        let mut said = |outcome| {
            app.wear(new.as_ref().map(|(_, cover): &(Arc<str>, Cover)| cover.clone()));
            app.news(News::Changed(Change::Portrait(new.clone()), outcome));
            assert!(!app.face.is_sending());
            app.said.take().unwrap().0
        };
        assert_eq!(&*said(Ok(Outcome::Pictured("a".into()))), "Your new picture is saved on Spotify");
        assert!(said(Ok(Outcome::Done)).contains("It can take a day"));
        assert!(said(Ok(Outcome::Unclear)).contains("did not confirm"));
        assert_eq!(&*said(Err("No.".into())), "Your picture stays as it was. No.");
    }
}
