//! Keeps the numbers of the statistics page up to date, but only while it is open.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use rustle_core::{Track, Uri};
use rustle_spotify::{Favourites, Head, Source, Span};

use super::{App, Page, View, now};
use crate::demo;
use crate::stats::{Collection, Listening, Period};

/// The title of the page with the songs heard most.
pub const MOST_PLAYED: &str = "Most played in Rustle";

pub struct Stats {
    pub period: Period,
    pub span: Span,
    pub listening: Listening,
    pub collection: Collection,
    pub favourites: HashMap<Span, Result<Favourites, Arc<str>>>,
    /// When the numbers for another period came, so that the charts grow again.
    pub since: Instant,
    asked: HashSet<Span>,
    /// Songs whose names were asked for once. Spotify does not know all of them any more.
    sought: HashSet<Uri>,
    /// When the liked songs were added, in seconds since 1970.
    added: HashMap<Uri, i64>,
    is_fresh: bool,
}

impl Default for Stats {
    fn default() -> Self {
        Self {
            period: Period::default(),
            span: Span::Weeks,
            listening: Listening::default(),
            collection: Collection::default(),
            favourites: HashMap::new(),
            since: Instant::now(),
            asked: HashSet::new(),
            sought: HashSet::new(),
            added: HashMap::new(),
            is_fresh: false,
        }
    }
}

/// The page with the favourite songs of a time.
pub fn top_songs(span: Span) -> Source {
    let title = match span {
        Span::Weeks => "Top songs of 4 weeks",
        Span::Months => "Top songs of 6 months",
        Span::Years => "Top songs of all time",
    };
    Source::Mix(title.into())
}

/// A page that Rustle has put together.
fn made(title: &str, about: &str, tracks: Vec<Track>) -> Page {
    let images = tracks.first().map(|track| track.album.images.clone()).unwrap_or_default();
    let head = Head { title: title.into(), subtitle: about.into(), images, total: tracks.len() };
    Page { head, tracks, since: Some(Instant::now()), complete: true, ..Page::default() }
}

impl App {
    /// Something that the numbers depend on has changed.
    pub(super) fn count_again(&mut self) {
        self.stats.is_fresh = false;
    }

    pub(super) fn keep_counting(&mut self) {
        let span = match self.view() {
            View::Stats => self.stats.span,
            View::Profile => Span::Weeks,
            _ => return,
        };
        if self.stats.asked.insert(span) {
            if self.is_demo {
                self.take_favourites(span, Ok(demo::favourites(span)));
            } else {
                self.ask(|library| library.favourites(span));
            }
        }
        if *self.view() == View::Stats && !std::mem::replace(&mut self.stats.is_fresh, true) {
            self.calculate();
        }
    }

    fn calculate(&mut self) {
        let now = now();
        self.stats.listening = Listening::new(&self.history, self.stats.period, now, rustle_win::clock_at);
        let liked = self.pages.get(&Source::Liked).map(|page| &*page.tracks).unwrap_or_default();
        self.stats.collection = Collection::new(liked, &self.stats.added, now);

        // The history only has the names of songs, not what they look like.
        let songs: Vec<Uri> = self.stats.listening.songs.iter().map(|(song, _)| *song).collect();
        let tracks: Vec<Track> = songs.iter().filter_map(|song| self.known(*song).cloned()).collect();
        let is_unknown = |song: &Uri| tracks.iter().all(|track| track.uri != *song);
        let unknown = songs.into_iter().filter(is_unknown).filter(|song| self.stats.sought.insert(*song)).collect();
        let page = made(MOST_PLAYED, "The songs you heard to the end most often", tracks);
        self.pages.insert(Source::Mix(MOST_PLAYED.into()), page);
        self.look_up(unknown);
    }

    pub(super) fn take_favourites(&mut self, span: Span, answer: Result<Favourites, Arc<str>>) {
        if let Ok(favourites) = &answer {
            let source = top_songs(span);
            if let Source::Mix(title) = &source {
                let page = made(title, "Counted by Spotify, on all your devices", favourites.songs.clone());
                self.pages.insert(source, page);
            }
        }
        self.stats.favourites.insert(span, answer);
    }

    /// Asks once more for what did not arrive.
    pub(super) fn ask_favourites_again(&mut self) {
        let favourites = &mut self.stats.favourites;
        favourites.retain(|_, answer| answer.is_ok());
        self.stats.asked.retain(|span| favourites.contains_key(span));
    }

    pub(super) fn take_added(&mut self, songs: Vec<(Uri, i64)>) {
        self.stats.added = songs.into_iter().collect();
        self.count_again();
    }

    /// A song that was liked just now, or no longer is.
    pub(super) fn note_like(&mut self, song: Uri, liked: bool) {
        if liked {
            self.stats.added.insert(song, now());
        } else {
            self.stats.added.remove(&song);
        }
        self.count_again();
    }

    pub(super) fn set_period(&mut self, period: Period) {
        (self.stats.period, self.stats.since) = (period, Instant::now());
        self.count_again();
    }
}
