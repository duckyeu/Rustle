//! Whom the listener follows, the pages of other people, and who can see a playlist.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustle_core::{Playlist, Uri};
use rustle_spotify::{Account, Audience, Change, Head, Listed, News, Outcome, Profile, Side, Someone, Source, Who};

use super::{App, View};
use crate::demo;

/// For so long, what was changed in Rustle counts more than Spotify's answers, which do not
/// keep up.
const LATELY: Duration = Duration::from_secs(5 * 60);
/// What has come this lately is not asked for again.
const FRESH: Duration = Duration::from_secs(20);
/// Between two questions about playlists that nobody has opened yet.
const PACE: Duration = Duration::from_secs(4);
/// The same after Spotify did not answer one of them.
const REST: Duration = Duration::from_secs(10 * 60);
/// Spotify never sends more of a list of people than this.
const MOST: usize = 1000;

/// Whose page or list it is. `None` stands for the listener.
pub type Whose = Option<Arc<str>>;

/// What Spotify has answered. It stays on screen while a newer answer is on its way.
pub struct Answer<T> {
    pub here: Option<T>,
    /// Why the last try did not work.
    pub failed: Option<Arc<str>>,
    at: Option<Instant>,
    /// Spotify has said it since the start. Otherwise it is from an earlier one.
    is_told: bool,
    /// The visit to its page for which it was asked for last.
    visit: Option<Instant>,
}

impl<T> Default for Answer<T> {
    fn default() -> Self {
        Self { here: None, failed: None, at: None, is_told: false, visit: None }
    }
}

impl<T> Answer<T> {
    fn take(&mut self, answer: Result<T, Arc<str>>) {
        self.at = Some(Instant::now());
        match answer {
            Ok(here) => (self.here, self.failed, self.is_told) = (Some(here), None, true),
            Err(reason) => self.failed = Some(reason),
        }
    }

    /// Whether it has to be asked for, which is so once per visit at most.
    fn is_wanted(&mut self, visit: Instant) -> bool {
        let is_new = self.visit.replace(visit) != Some(visit);
        is_new && (self.failed.take().is_some() || self.at.is_none_or(|at| at.elapsed() > FRESH))
    }
}

/// Whether the listener wants to follow somebody, as they said last.
struct Wish {
    someone: Someone,
    follow: bool,
    at: Instant,
    /// How many such changes Spotify has not answered yet.
    open: u32,
}

impl Wish {
    /// Counts more than Spotify's lists, which do not keep up.
    fn is_fresh(&self) -> bool {
        self.open > 0 || self.at.elapsed() < LATELY
    }
}

#[derive(Default)]
pub struct People {
    followed: HashSet<Who>,
    /// The followed artists are known from the place where Spotify keeps them. What stands on
    /// the profile is older than that.
    is_told: bool,
    /// Whom the listener has just followed or left.
    lately: HashMap<Who, Wish>,
    profiles: HashMap<Arc<str>, Answer<Profile>>,
    circles: HashMap<(Whose, Side), Answer<Vec<Someone>>>,
    /// Those of which Spotify has only sent the beginning.
    cut: HashSet<(Whose, Side)>,
    /// Whether the listener's own playlists are private, as far as it is known.
    private: HashMap<Uri, Answer<bool>>,
    /// Playlists for which that is being changed.
    showing: HashSet<Uri>,
    /// When to ask about the next playlist.
    look_at: Option<Instant>,
}

impl People {
    /// Begins with what was known last time.
    pub(super) fn new(profile: Option<&Profile>, private: &HashMap<Uri, bool>) -> Self {
        let follows = profile.and_then(|profile| profile.follows.as_ref()).into_iter().flatten();
        let known = |(uri, private): (&Uri, &bool)| (*uri, Answer { here: Some(*private), ..Answer::default() });
        Self {
            followed: follows.map(|someone| someone.who.clone()).collect(),
            private: private.iter().map(known).collect(),
            ..Self::default()
        }
    }

    /// What the next start needs to know.
    pub(super) fn known_private(&self) -> HashMap<Uri, bool> {
        self.private.iter().filter_map(|(uri, answer)| Some((*uri, answer.here?))).collect()
    }

    /// The connection is back: whatever did not come is asked for again.
    pub(super) fn retry(&mut self) {
        let lost = |failed: &Option<Arc<str>>| failed.is_some();
        self.profiles.values_mut().filter(|answer| lost(&answer.failed)).for_each(|answer| answer.visit = None);
        self.circles.values_mut().filter(|answer| lost(&answer.failed)).for_each(|answer| answer.visit = None);
        for answer in self.private.values_mut().filter(|answer| lost(&answer.failed)) {
            (answer.visit, answer.at) = (None, None);
        }
        self.look_at = None;
    }

    /// Brings a list of those whom the listener follows up to date.
    fn correct(&mut self, list: &mut Vec<Someone>) {
        let is_all = list.len() < MOST;
        self.lately.retain(|_, wish| wish.is_fresh());
        for (who, wish) in &self.lately {
            match list.iter().position(|one| one.who == *who) {
                None if wish.follow => list.insert(0, wish.someone.clone()),
                Some(place) if !wish.follow => drop(list.remove(place)),
                _ => {}
            }
        }
        // People are only known from here. Artists may have been told by themselves.
        let is_told = self.is_told;
        self.followed.retain(|who| !is_all || is_told && matches!(who, Who::Artist(_)));
        let news = list.iter().filter(|one| !(is_told && matches!(one.who, Who::Artist(_))));
        self.followed.extend(news.map(|one| one.who.clone()));
    }
}

/// One more or one less.
fn count(number: &mut Option<u64>, more: bool) {
    let before = number.unwrap_or(0);
    *number = Some(if more { before + 1 } else { before.saturating_sub(1) });
}

impl App {
    pub fn follows(&self, who: &Who) -> bool {
        self.people.followed.contains(who)
    }

    /// The profile of somebody else, as far as it is here.
    pub fn person(&self, account: &str) -> Option<&Answer<Profile>> {
        self.people.profiles.get(account)
    }

    /// Somebody out of the lists that are here. Good enough until their profile has come.
    pub fn glimpse(&self, account: &str) -> Option<&Someone> {
        let lists = self.people.circles.values().filter_map(|answer| answer.here.as_ref());
        lists.flatten().find(|one| matches!(&one.who, Who::Person(who) if **who == *account))
    }

    /// What somebody's profile says about a playlist.
    pub(super) fn listed(&self, playlist: Uri) -> Option<Head> {
        let profiles = self.people.profiles.values().filter_map(|answer| answer.here.as_ref());
        let listed = profiles.flat_map(|profile| &profile.playlists).find(|listed| listed.uri == playlist)?;
        Some(Head { title: listed.name.to_string(), images: listed.images.clone(), ..Head::default() })
    }

    /// A playlist does not stand on the listener's profile any more.
    pub(super) fn unlist(&mut self, playlist: Uri) {
        let Some(you) = &mut self.profile else { return };
        let before = you.playlists.len();
        you.playlists.retain(|listed| listed.uri != playlist);
        let gone = (before - you.playlists.len()) as u64;
        you.total = you.total.map(|total| total.saturating_sub(gone));
    }

    pub fn circle(&self, whose: &Whose, side: Side) -> Option<&Answer<Vec<Someone>>> {
        self.people.circles.get(&(whose.clone(), side))
    }

    /// Whether that list goes on after its end, as far as Rustle can tell.
    pub fn is_cut(&self, whose: &Whose, side: Side) -> bool {
        self.people.cut.contains(&(whose.clone(), side))
    }

    pub fn is_me(&self, who: &Who) -> bool {
        matches!(who, Who::Person(account) if self.profile.as_ref().is_some_and(|you| you.account == *account))
    }

    /// Where to find out more about somebody.
    pub fn page_of(&self, who: &Who) -> View {
        match who {
            Who::Artist(uri) => View::Page(Source::Item(*uri)),
            Who::Person(_) if self.is_me(who) => View::Profile,
            Who::Person(account) => View::Person(account.clone()),
        }
    }

    /// Follows somebody, or no longer does. It shows at once, and is taken back if Spotify
    /// refuses.
    pub(super) fn toggle_follow(&mut self, someone: Someone) {
        let follow = !self.follows(&someone.who);
        self.show_follow(&someone, follow);
        let who = someone.who.clone();
        let open = 1 + self.people.lately.get(&who).map_or(0, |wish| wish.open);
        self.people.lately.insert(who.clone(), Wish { someone, follow, at: Instant::now(), open });
        self.change(Change::Follow(who, follow));
    }

    fn show_follow(&mut self, someone: &Someone, follow: bool) {
        let (people, who) = (&mut self.people, &someone.who);
        let is_new = if follow { people.followed.insert(who.clone()) } else { people.followed.remove(who) };
        if !is_new {
            return;
        }
        if let Some(you) = &mut self.profile {
            count(&mut you.following, follow);
            let list = you.follows.get_or_insert_default();
            list.retain(|one| one.who != *who);
            if follow {
                list.insert(0, someone.clone());
            }
        }
        // Whoever was left stays in the open list for now, so that a slip can be undone.
        let list = people.circles.get_mut(&(None, Side::Following)).and_then(|answer| answer.here.as_mut());
        if let Some(list) = list.filter(|list| follow && !list.iter().any(|one| one.who == *who)) {
            list.insert(0, someone.clone());
        }
        let Who::Person(account) = who else { return };
        if let Some(them) = people.profiles.get_mut(account).and_then(|answer| answer.here.as_mut()) {
            count(&mut them.followers, follow);
            them.is_followed = follow;
        }
    }

    /// Spotify has answered the wish to follow somebody. Returns it if it was the last one:
    /// after an earlier one, the listener has changed their mind already.
    fn answered(&mut self, who: &Who) -> Option<&Wish> {
        let wish = self.people.lately.get_mut(who)?;
        wish.open = wish.open.saturating_sub(1);
        (wish.open == 0).then_some(&*wish)
    }

    /// Spotify has followed somebody, or no longer does.
    pub(super) fn followed(&mut self, who: &Who, follow: bool) {
        let Some(name) = self.answered(who).map(|wish| wish.someone.name.clone()) else { return };
        self.say(if follow { format!("You follow {name} now") } else { format!("You no longer follow {name}") });
        self.keep_library();
    }

    pub(super) fn not_followed(&mut self, who: &Who, follow: bool) {
        let Some(someone) = self.answered(who).map(|wish| wish.someone.clone()) else { return };
        self.people.lately.remove(who);
        self.show_follow(&someone, !follow);
        // Maybe only the answer was lost. This tells how it really is.
        self.ask(rustle_spotify::Library::playlists);
    }

    /// The followed artists, from the place where Spotify keeps them.
    pub(super) fn take_followed(&mut self, artists: Vec<Uri>) {
        let people = &mut self.people;
        people.is_told = true;
        people.followed.retain(|who| matches!(who, Who::Person(_)));
        people.followed.extend(artists.into_iter().map(Who::Artist));
        for (who, wish) in people.lately.iter().filter(|(_, wish)| wish.is_fresh()) {
            if wish.follow {
                people.followed.insert(who.clone())
            } else {
                people.followed.remove(who)
            };
        }
    }

    /// Learns from the listener's own profile whom they follow.
    pub(super) fn learn_from(&mut self, profile: &mut Profile) {
        let Some(list) = &mut profile.follows else {
            profile.follows = self.profile.as_ref().and_then(|before| before.follows.clone());
            return;
        };
        let before = list.len();
        self.people.correct(list);
        profile.following = profile.following.map(|count| (count + list.len() as u64).saturating_sub(before as u64));
    }

    pub(super) fn take_person(&mut self, account: Arc<str>, mut answer: Result<Profile, Arc<str>>) {
        if let Ok(profile) = &mut answer {
            let who = Who::Person(account.clone());
            match self.people.lately.get(&who).filter(|wish| wish.is_fresh()) {
                Some(wish) if wish.follow != profile.is_followed => count(&mut profile.followers, wish.follow),
                Some(_) => {}
                None if profile.is_followed => drop(self.people.followed.insert(who)),
                None => {}
            }
        }
        self.people.profiles.entry(account).or_default().take(answer);
    }

    pub(super) fn take_circle(&mut self, whose: Whose, side: Side, mut answer: Result<Vec<Someone>, Arc<str>>) {
        let list = (whose, side);
        if let Ok(all) = &mut answer {
            let is_cut = all.len() >= MOST;
            if is_cut {
                self.people.cut.insert(list.clone())
            } else {
                self.people.cut.remove(&list)
            };
            if list == (None, Side::Following) {
                self.people.correct(all);
                if let Some(you) = &mut self.profile {
                    you.follows = Some(all.clone());
                    // Otherwise only the profile knows how many there are.
                    if !is_cut {
                        you.following = Some(all.len() as u64);
                    }
                }
            }
        }
        self.people.circles.entry(list).or_default().take(answer);
    }

    /// Reads what the page on screen shows, once per visit: it may have changed on the phone.
    pub(super) fn keep_people(&mut self) {
        let visit = self.view_at;
        match self.view().clone() {
            View::Person(account) => {
                if self.people.profiles.entry(account.clone()).or_default().is_wanted(visit) {
                    self.read_person(account);
                }
            }
            View::Circle(whose, side) => {
                if self.people.circles.entry((whose.clone(), side)).or_default().is_wanted(visit) {
                    self.read_circle(whose, side);
                }
            }
            View::Page(Source::Item(uri)) => self.keep_private(uri, visit),
            _ => {}
        }
        self.look_behind();
    }

    fn keep_private(&mut self, playlist: Uri, visit: Instant) {
        let is_own = self.playlist(playlist).is_some_and(|playlist| playlist.owned);
        if is_own && self.people.private.entry(playlist).or_default().is_wanted(visit) {
            self.read_private(playlist);
        }
    }

    /// The listener wants to see the page after all.
    pub(super) fn retry_people(&mut self) {
        match self.view().clone() {
            View::Person(account) => {
                self.people.profiles.remove(&account);
            }
            View::Circle(whose, side) => {
                self.people.circles.remove(&(whose, side));
            }
            _ => {}
        }
    }

    fn read_person(&mut self, account: Arc<str>) {
        if self.is_demo {
            return self.news(demo::person(&account));
        }
        self.ask(|library| library.person(account));
    }

    fn read_circle(&mut self, whose: Whose, side: Side) {
        if self.is_demo {
            return self.news(demo::circle(whose, side));
        }
        self.ask(|library| library.circle(whose, side));
    }

    fn read_private(&mut self, playlist: Uri) {
        if self.is_demo {
            // What was changed since the start stays.
            let known = self.people.private.get(&playlist).filter(|answer| answer.is_told);
            let known = known.and_then(|answer| answer.here);
            let news = known.map_or_else(|| demo::private(playlist), |known| News::Private(playlist, Ok(known)));
            return self.news(news);
        }
        self.ask(|library| library.private(playlist));
    }

    /// Finds out little by little which of the listener's playlists are private, so that the
    /// library can show it. What is known is remembered, but a lock is checked again at every
    /// start: the playlist may have been opened to everybody on the phone.
    fn look_behind(&mut self) {
        if self.is_demo || self.account != Account::Online {
            return;
        }
        let at = *self.people.look_at.get_or_insert_with(|| Instant::now() + PACE);
        let Some(next) = self.next_unsure() else { return };
        if self.is_due(Some(at)) {
            // The answer says when to go on. Nobody asks twice for the same meanwhile.
            self.people.look_at = Some(Instant::now() + REST);
            self.read_private(next);
        }
    }

    /// A playlist about which nobody has asked since the start. One that was open for
    /// everybody has no lock that could be wrong.
    fn next_unsure(&self) -> Option<Uri> {
        let is_unsure = |answer: &Answer<bool>| answer.at.is_none() && answer.here != Some(false);
        let mut own = self.playlists.iter().filter(|playlist| playlist.owned).map(|playlist| playlist.uri);
        own.find(|uri| self.people.private.get(uri).is_none_or(is_unsure))
    }

    pub(super) fn take_private(&mut self, playlist: Uri, answer: Result<bool, Arc<str>>) {
        self.people.look_at = Some(Instant::now() + if answer.is_err() { REST } else { PACE });
        // While it is being changed, nobody knows from when the answer is.
        if !self.is_showing(playlist) {
            self.people.private.entry(playlist).or_default().take(answer);
        }
    }

    /// Whether the menu about a playlist should ask who can see it. It may have changed on the
    /// phone, but once per visit to a page is enough.
    pub fn is_audience_due(&self, playlist: Uri) -> bool {
        let is_asked = |answer: &Answer<bool>| answer.visit == Some(self.view_at);
        !self.is_showing(playlist) && !self.people.private.get(&playlist).is_some_and(is_asked)
    }

    pub(super) fn need_audience(&mut self, playlist: Uri) {
        if self.people.private.entry(playlist).or_default().is_wanted(self.view_at) {
            self.read_private(playlist);
        }
    }

    /// Who can see one of the listener's playlists. `None` as long as Rustle does not know.
    pub fn audience(&self, playlist: &Playlist) -> Option<Audience> {
        if !playlist.owned {
            return None;
        }
        let answer = self.people.private.get(&playlist.uri);
        // What an earlier start has found out is worth less than what the library says today.
        let is_old = answer.is_some_and(|answer| !answer.is_told);
        let is_private = answer.and_then(|answer| answer.here).filter(|_| !(is_old && playlist.public));
        match is_private {
            Some(true) => Some(Audience::Private),
            _ if playlist.public => Some(Audience::Profile),
            Some(false) => Some(Audience::Public),
            None => None,
        }
    }

    /// Whether Spotify is being told who can see a playlist.
    pub fn is_showing(&self, playlist: Uri) -> bool {
        self.people.showing.contains(&playlist)
    }

    /// Nobody should believe that a playlist is private while it is not. So this only shows
    /// once Spotify has done it.
    pub(super) fn show(&mut self, playlist: Uri) {
        self.people.showing.insert(playlist);
        self.say("Changing who can see it ...");
    }

    pub(super) fn shown(&mut self, playlist: Uri, to: Audience, outcome: &Outcome) {
        self.people.showing.remove(&playlist);
        if *outcome == Outcome::Unclear {
            self.say("Spotify did not confirm it. Look again in a moment who can see the playlist.");
            return self.read_private(playlist);
        }
        self.take_private(playlist, Ok(to == Audience::Private));
        let is_public = to == Audience::Profile;
        let Some(entry) = self.playlists.iter_mut().find(|entry| entry.uri == playlist) else { return };
        entry.public = is_public;
        let (name, images) = (entry.name.clone(), entry.images.clone());
        self.unlist(playlist);
        if let Some(you) = self.profile.as_mut().filter(|_| is_public) {
            you.playlists.insert(0, Listed { uri: playlist, name: name.clone(), images, followers: 0 });
            you.total = you.total.map(|total| total + 1);
        }
        self.say(match to {
            Audience::Private => format!("{name} is private now"),
            Audience::Public => format!("Everyone who has the link can open {name} now"),
            Audience::Profile => format!("{name} is on your profile now"),
        });
        self.keep_library();
    }

    /// Part of it may have worked, so Spotify is asked how it is now.
    pub(super) fn not_shown(&mut self, playlist: Uri) {
        self.people.showing.remove(&playlist);
        self.read_private(playlist);
        self.ask(rustle_spotify::Library::playlists);
    }

    /// Rustle has made this playlist private from the start.
    pub(super) fn is_new_and_private(&mut self, playlist: Uri) {
        self.take_private(playlist, Ok(true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;

    fn app() -> App {
        App::new(&egui::Context::default(), std::env::temp_dir().join("rustle-tests-without-files"), true)
    }

    fn person(name: &str) -> Someone {
        Someone { who: Who::Person(name.into()), name: name.into(), images: Arc::default(), followers: 2 }
    }

    fn names(app: &App) -> Vec<Arc<str>> {
        let follows = app.profile.as_ref().and_then(|profile| profile.follows.clone()).unwrap_or_default();
        follows.into_iter().map(|one| one.name).collect()
    }

    fn following(app: &App) -> u64 {
        app.profile.as_ref().and_then(|profile| profile.following).unwrap_or(0)
    }

    #[test]
    fn whoever_is_followed_stays_although_spotify_is_slow() {
        let mut app = app();
        let (before, count) = (names(&app), following(&app));
        let new = person("somebody-new");
        app.toggle_follow(new.clone());
        assert!(app.follows(&new.who) && following(&app) == count + 1);
        // Spotify's next answers do not know about it yet.
        app.news(demo::profile());
        assert!(app.follows(&new.who) && following(&app) == count + 1);
        assert_eq!(names(&app).len(), before.len() + 1);
        app.news(demo::circle(None, Side::Following));
        assert!(app.follows(&new.who) && following(&app) == count + 1);
        // Left again, and Spotify's answer still has them.
        let artist = app.profile.as_ref().unwrap().follows.as_ref().unwrap()[1].clone();
        app.toggle_follow(artist.clone());
        app.toggle_follow(new.clone());
        app.news(demo::profile());
        assert!(!app.follows(&artist.who) && !app.follows(&new.who) && following(&app) == count - 1);
        let Who::Artist(uri) = artist.who else { panic!("the demo listener follows artists first") };
        app.news(News::Followed(vec![uri]));
        assert!(!app.follows(&artist.who));
    }

    #[test]
    fn the_first_thousand_are_not_everybody() {
        let mut app = app();
        let (own, beyond) = ((None, Side::Following), person("beyond"));
        let many: Vec<Someone> = (0..MOST).map(|number| person(&format!("one-{number}"))).collect();
        app.profile.as_mut().unwrap().following = Some(2310);
        app.people.followed.insert(beyond.who.clone());
        app.news(News::Circle(own.0.clone(), own.1, Ok(many.clone())));
        assert!(app.is_cut(&own.0, own.1) && following(&app) == 2310);
        assert!(app.follows(&beyond.who), "a list without its end does not say who is missing");
        // Without one of them it is shorter, but still no more than the beginning.
        app.toggle_follow(many[3].clone());
        app.news(News::Circle(own.0.clone(), own.1, Ok(many)));
        assert!(app.is_cut(&own.0, own.1) && following(&app) == 2309);
        let about = crate::circle::summary(&app, &own.0, own.1);
        assert_eq!(about, "You follow 2,309 artists and people. These are 999 of them.");
        // One that is complete counts again.
        app.news(News::Circle(own.0.clone(), own.1, Ok(vec![person("one-1")])));
        assert!(!app.is_cut(&own.0, own.1) && following(&app) == 1 && !app.follows(&beyond.who));
        assert_eq!(crate::circle::summary(&app, &own.0, own.1), "You follow 1 person");
    }

    #[test]
    fn a_refused_follow_is_taken_back() {
        let mut app = app();
        let (before, count) = (names(&app), following(&app));
        let new = person("somebody-new");
        app.toggle_follow(new.clone());
        app.news(News::Changed(Change::Follow(new.who.clone(), true), Err("No.".into())));
        assert!(!app.follows(&new.who) && names(&app) == before && following(&app) == count);
        let old = app.profile.as_ref().unwrap().follows.as_ref().unwrap()[0].clone();
        app.toggle_follow(old.clone());
        app.news(News::Changed(Change::Follow(old.who.clone(), false), Err("No.".into())));
        assert!(app.follows(&old.who) && names(&app) == before && following(&app) == count);
    }

    #[test]
    fn only_the_answer_to_the_last_press_counts() {
        let mut app = app();
        let new = person("somebody-new");
        let answer = |follow, outcome: Result<Outcome, Arc<str>>| {
            News::Changed(Change::Follow(new.who.clone(), follow), outcome)
        };
        // Without the demo nobody answers, like on a slow line.
        let press = |app: &mut App, times: usize| {
            app.is_demo = false;
            (0..times).for_each(|_| app.toggle_follow(new.clone()));
            app.is_demo = true;
        };
        press(&mut app, 3);
        assert!(app.follows(&new.who));
        app.said = None;
        app.news(answer(true, Err("No.".into())));
        assert!(app.follows(&new.who), "the listener has pressed again since then");
        app.said = None;
        app.news(answer(false, Ok(Outcome::Done)));
        assert!(app.said.is_none(), "that is not how it ends");
        app.news(answer(true, Ok(Outcome::Done)));
        assert!(app.follows(&new.who));
        assert_eq!(&*app.said.as_ref().unwrap().0, "You follow somebody-new now");

        press(&mut app, 2);
        app.news(answer(false, Ok(Outcome::Done)));
        app.news(answer(true, Err("No.".into())));
        assert!(!app.follows(&new.who), "it stays as Spotify has it");
    }

    #[test]
    fn a_lock_from_an_earlier_start_is_checked() {
        let mut app = app();
        let is_open = |playlist: &&Playlist| playlist.owned && app.audience(playlist) != Some(Audience::Private);
        let mut own = app.playlists.iter().filter(is_open);
        let list = own.next().unwrap().clone();
        let other = own.next().unwrap().uri;
        drop(own);
        app.people = People::new(None, &HashMap::from([(list.uri, true), (other, false)]));
        let place = app.playlists.iter().position(|playlist| playlist.uri == list.uri).unwrap();
        app.playlists[place].public = false;
        assert_eq!(app.audience(&app.playlists[place]), Some(Audience::Private), "as far as anybody knows");
        app.playlists[place].public = true;
        assert_eq!(app.audience(&app.playlists[place]), Some(Audience::Profile), "today's library knows better");

        // Not being told changes nothing about that.
        app.people.private.get_mut(&list.uri).unwrap().take(Err("No.".into()));
        assert_eq!(app.audience(&app.playlists[place]), Some(Audience::Profile));
        app.people = People::new(None, &HashMap::from([(list.uri, true), (other, false)]));

        app.playlists.retain(|playlist| playlist.uri == list.uri || playlist.uri == other);
        assert_eq!(app.next_unsure(), Some(list.uri));
        assert!(app.is_audience_due(list.uri));
        app.need_audience(list.uri);
        assert!(!app.is_audience_due(list.uri), "once per visit is enough");
        assert_eq!(app.next_unsure(), None, "and one without a lock can wait until it is opened");
        app.playlists[0].public = false;
        assert_eq!(app.audience(&app.playlists[0]), Some(Audience::Public));
        app.view_at -= Duration::from_secs(1);
        assert!(app.is_audience_due(list.uri));

        // After a failure Rustle asks for nothing more for a while.
        app.news(News::Private(list.uri, Err("No.".into())));
        assert!(app.people.look_at.unwrap() > Instant::now() + REST / 2);
        app.people.retry();
        assert!(app.people.look_at.is_none());

        // And while an answer takes its time, nobody asks for the same again.
        app.is_demo = false;
        app.account = Account::Online;
        app.people = People::new(None, &HashMap::from([(list.uri, true)]));
        app.people.look_at = Some(Instant::now());
        app.look_behind();
        assert!(app.people.look_at.unwrap() > Instant::now() + REST / 2);
        app.news(News::Private(list.uri, Ok(true)));
        assert!(app.people.look_at.unwrap() <= Instant::now() + PACE);
    }

    #[test]
    fn a_playlist_is_only_called_private_when_it_is() {
        let mut app = app();
        let playlist = app.playlists.iter().find(|playlist| playlist.owned && playlist.public).unwrap().clone();
        let uri = playlist.uri;
        let audience = |app: &App| app.audience(app.playlist(uri).unwrap());
        assert_eq!(audience(&app), Some(Audience::Profile));
        app.show(uri);
        assert!(app.is_showing(uri) && audience(&app) == Some(Audience::Profile));
        let change = Change::Show { playlist: uri, to: Audience::Private };
        app.news(News::Changed(change.clone(), Err("No.".into())));
        assert!(!app.is_showing(uri) && audience(&app) != Some(Audience::Private));
        let on_profile = |app: &App| app.profile.as_ref().unwrap().playlists.iter().any(|listed| listed.uri == uri);
        assert!(on_profile(&app));
        app.news(News::Changed(change, Ok(Outcome::Done)));
        assert!(audience(&app) == Some(Audience::Private) && !on_profile(&app));
        let foreign = app.playlists.iter().find(|playlist| !playlist.owned).unwrap();
        assert_eq!(app.audience(foreign), None);
    }

    #[test]
    fn what_is_known_is_there_at_the_next_start() {
        let app = app();
        let private = app.people.known_private();
        assert!(private.values().any(|private| *private));
        let again = People::new(app.profile.as_ref(), &private);
        assert_eq!(again.known_private(), private);
        assert_eq!(again.followed, app.people.followed);
    }
}
