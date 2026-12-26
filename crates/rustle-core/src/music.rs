use std::fmt;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::Uri;

/// A playing time in milliseconds. Shown the way players show it: `3:07` or `1:02:45`.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Length(pub u32);

impl Length {
    pub const fn duration(self) -> Duration {
        Duration::from_millis(self.0 as u64)
    }

    /// For totals, where seconds would only be noise: `48 min` or `2 h 5 min`.
    pub fn rough(self) -> String {
        match (self.0.div_ceil(60_000) / 60, self.0.div_ceil(60_000) % 60) {
            (0, minutes) => format!("{minutes} min"),
            (hours, 0) => format!("{hours} h"),
            (hours, minutes) => format!("{hours} h {minutes} min"),
        }
    }
}

impl fmt::Display for Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = self.0 / 1000;
        let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        if hours > 0 {
            write!(f, "{hours}:{minutes:02}:{seconds:02}")
        } else {
            write!(f, "{minutes}:{seconds:02}")
        }
    }
}

impl std::iter::Sum for Length {
    fn sum<I: Iterator<Item = Self>>(lengths: I) -> Self {
        Self(lengths.fold(0, |total, length| total.saturating_add(length.0)))
    }
}

/// A release date, as exact as the catalogue knows it: `1999`, `1999-04` or `1999-04-21`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ReleaseDate {
    pub year: u16,
    /// 1 to 12, or 0 if unknown.
    pub month: u8,
    /// 1 to 31, or 0 if unknown.
    pub day: u8,
}

impl ReleaseDate {
    /// Days since 1970, if the exact day is known.
    pub fn days(self) -> Option<i64> {
        if self.month == 0 || self.day == 0 {
            return None;
        }
        // The year begins in March here, so that the leap day is its last one.
        let (month, day) = (i64::from(self.month), i64::from(self.day));
        let year = i64::from(self.year) - i64::from(month <= 2);
        let in_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
        Some(year * 365 + year / 4 - year / 100 + year / 400 + in_year - 719_468)
    }
}

impl FromStr for ReleaseDate {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        const WRONG: &str = "not a release date";
        let mut parts = text.split('-');
        let mut next = |max: u16| match parts.next() {
            None => Ok(0),
            Some(part) => part.parse().ok().filter(|&n: &u16| n <= max).ok_or(WRONG),
        };
        let (year, month, day) = (next(9999)?, next(12)?, next(31)?);
        if parts.next().is_some() || year == 0 {
            return Err(WRONG);
        }
        Ok(Self {
            year,
            month: month as u8,
            day: day as u8,
        })
    }
}

impl TryFrom<String> for ReleaseDate {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<ReleaseDate> for String {
    fn from(date: ReleaseDate) -> Self {
        date.to_string()
    }
}

impl fmt::Display for ReleaseDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}", self.year)?;
        if self.month > 0 {
            write!(f, "-{:02}", self.month)?;
        }
        if self.day > 0 {
            write!(f, "-{:02}", self.day)?;
        }
        Ok(())
    }
}

/// A picture on the web, in one of several sizes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    pub url: Arc<str>,
    /// Pixels, or 0 if the catalogue does not say.
    #[serde(default)]
    pub width: u32,
}

impl Image {
    /// The smallest picture that still looks sharp at `pixels`, or else the largest.
    pub fn best(images: &[Self], pixels: u32) -> Option<&Self> {
        let sharp = images
            .iter()
            .filter(|image| image.width >= pixels)
            .min_by_key(|image| image.width);
        sharp.or_else(|| images.iter().max_by_key(|image| image.width))
    }
}

/// An artist as named on a song or album.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtistRef {
    /// Missing for local files and a few very old entries.
    pub uri: Option<Uri>,
    pub name: Arc<str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artist {
    pub uri: Uri,
    pub name: Arc<str>,
    pub images: Arc<[Image]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AlbumKind {
    Album,
    Single,
    Compilation,
}

/// An album as named on a song. Shared between all songs of the album.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumRef {
    pub uri: Option<Uri>,
    pub name: Arc<str>,
    pub kind: AlbumKind,
    pub artists: Arc<[ArtistRef]>,
    pub released: Option<ReleaseDate>,
    pub images: Arc<[Image]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Album {
    pub info: Arc<AlbumRef>,
    pub label: Option<Arc<str>>,
    pub copyright: Option<Arc<str>>,
    pub total_tracks: u32,
    /// May hold fewer than `total_tracks` until everything is loaded.
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub uri: Uri,
    pub name: Arc<str>,
    pub artists: Arc<[ArtistRef]>,
    pub album: Arc<AlbumRef>,
    pub length: Length,
    pub disc: u16,
    pub number: u16,
    pub explicit: bool,
    /// False if it is not available to this listener.
    pub playable: bool,
}

impl Track {
    /// `First, Second, Third`
    pub fn artist_line(&self) -> String {
        join_names(&self.artists)
    }
}

pub(crate) fn join_names(artists: &[ArtistRef]) -> String {
    artists
        .iter()
        .map(|artist| &*artist.name)
        .collect::<Vec<_>>()
        .join(", ")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Show {
    pub uri: Uri,
    pub name: Arc<str>,
    pub publisher: Option<Arc<str>>,
    pub description: Arc<str>,
    pub images: Arc<[Image]>,
    pub total_episodes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Episode {
    pub uri: Uri,
    pub name: Arc<str>,
    pub description: Arc<str>,
    /// Missing when the episode comes from a list that does not name its show.
    pub show: Option<Arc<Show>>,
    pub images: Arc<[Image]>,
    pub length: Length,
    pub released: Option<ReleaseDate>,
    pub explicit: bool,
    pub playable: bool,
    /// Where the listener stopped last time.
    pub resume_at: Length,
    pub finished: bool,
}

/// Anything that can be put into a queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Playable {
    Track(Track),
    Episode(Episode),
}

impl Playable {
    pub fn uri(&self) -> Uri {
        match self {
            Self::Track(track) => track.uri,
            Self::Episode(episode) => episode.uri,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Track(track) => &track.name,
            Self::Episode(episode) => &episode.name,
        }
    }

    /// The line below the title: the artists, or the name of the show.
    pub fn byline(&self) -> String {
        match self {
            Self::Track(track) => track.artist_line(),
            Self::Episode(episode) => episode
                .show
                .as_ref()
                .map(|show| show.name.to_string())
                .unwrap_or_default(),
        }
    }

    pub fn length(&self) -> Length {
        match self {
            Self::Track(track) => track.length,
            Self::Episode(episode) => episode.length,
        }
    }

    pub fn images(&self) -> &[Image] {
        match self {
            Self::Track(track) => &track.album.images,
            Self::Episode(episode) => &episode.images,
        }
    }

    pub fn is_playable(&self) -> bool {
        match self {
            Self::Track(track) => track.playable,
            Self::Episode(episode) => episode.playable,
        }
    }
}

/// One row of a playlist or of the saved songs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Seconds since 1970, or `None` for very old rows.
    pub added_at: Option<i64>,
    /// `None` for rows that can be listed but not played here, such as local files.
    pub item: Option<Playable>,
    /// What the row is called if there is no item.
    pub fallback_name: Option<Arc<str>>,
}

/// A folder that playlists are kept in.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Folder {
    pub id: Arc<str>,
    pub name: Arc<str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub uri: Uri,
    pub name: Arc<str>,
    pub description: Arc<str>,
    pub owner_id: Arc<str>,
    pub owner_name: Arc<str>,
    pub images: Arc<[Image]>,
    pub total: u32,
    pub public: bool,
    pub collaborative: bool,
    /// Whether it is the listener's own.
    pub owned: bool,
    /// Whether the listener may add and remove songs.
    pub editable: bool,
    /// The folders around it, from the outermost one.
    pub folders: Arc<[Folder]>,
    /// Changes with every edit. Sent along with edits, so that two devices cannot
    /// overwrite each other's work unnoticed.
    pub snapshot: Arc<str>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_the_days_of_a_date() {
        let days = |text: &str| text.parse::<ReleaseDate>().unwrap().days();
        assert_eq!(
            (days("1970-01-01"), days("2000-02-29"), days("2024-03-01")),
            (Some(0), Some(11016), Some(19783))
        );
        assert_eq!((days("1999-04"), days("1999")), (None, None));
    }

    #[test]
    fn lengths_read_like_a_player() {
        let shown = |ms| Length(ms).to_string();
        assert_eq!((shown(0), shown(187_900)), ("0:00".into(), "3:07".into()));
        assert_eq!(
            (shown(3_599_999), shown(3_765_000)),
            ("59:59".into(), "1:02:45".into())
        );
        assert_eq!(Length(2_830_000).rough(), "48 min");
        assert_eq!(
            (Length(7_200_000).rough(), Length(7_500_000).rough()),
            ("2 h".into(), "2 h 5 min".into())
        );
        assert_eq!(
            [Length(u32::MAX), Length(1)].into_iter().sum::<Length>(),
            Length(u32::MAX)
        );
    }

    #[test]
    fn release_dates_keep_their_precision_and_order() {
        for text in ["1999", "1999-04", "1999-04-21"] {
            assert_eq!(text.parse::<ReleaseDate>().unwrap().to_string(), text);
        }
        for text in [
            "",
            "0000",
            "1999-13",
            "1999-04-32",
            "1999-04-21-7",
            "soon",
            "-5",
        ] {
            assert!(text.parse::<ReleaseDate>().is_err(), "{text}");
        }
        assert!("1999-12-31".parse::<ReleaseDate>().unwrap() < "2000".parse().unwrap());
    }

    #[test]
    fn picks_a_picture_that_is_just_large_enough() {
        let image = |width| Image {
            url: format!("https://example.com/{width}").into(),
            width,
        };
        let images = [image(640), image(64), image(300)];
        let best = |pixels| Image::best(&images, pixels).unwrap().width;
        assert_eq!(
            (best(40), best(64), best(65), best(300), best(900)),
            (64, 64, 300, 300, 640)
        );
        assert_eq!(Image::best(&[], 64), None);
    }
}
