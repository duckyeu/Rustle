use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// What a [`Uri`] points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Track,
    Album,
    Artist,
    Playlist,
    Show,
    Episode,
    Audiobook,
    Chapter,
}

impl Kind {
    const ALL: [Self; 8] = [
        Self::Track,
        Self::Album,
        Self::Artist,
        Self::Playlist,
        Self::Show,
        Self::Episode,
        Self::Audiobook,
        Self::Chapter,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Album => "album",
            Self::Artist => "artist",
            Self::Playlist => "playlist",
            Self::Show => "show",
            Self::Episode => "episode",
            Self::Audiobook => "audiobook",
            Self::Chapter => "chapter",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }
}

const ID_LENGTH: usize = 22;

/// The address of something in the catalogue. Small and copyable, because lists hold
/// tens of thousands of them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Uri {
    kind: Kind,
    /// Always ASCII letters and digits.
    id: [u8; ID_LENGTH],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UriError {
    /// Not a Spotify link or URI at all.
    NotALink,
    /// A valid link to something Rustle has no page for, such as a user or a concert.
    UnknownKind,
    BadId,
}

impl fmt::Display for UriError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotALink => "This is not a Spotify link.",
            Self::UnknownKind => "Rustle cannot open this kind of link.",
            Self::BadId => "This link is incomplete.",
        })
    }
}

impl std::error::Error for UriError {}

impl Uri {
    pub fn new(kind: Kind, id: &str) -> Result<Self, UriError> {
        let id: [u8; ID_LENGTH] = id.as_bytes().try_into().map_err(|_| UriError::BadId)?;
        if id.iter().all(u8::is_ascii_alphanumeric) {
            Ok(Self { kind, id })
        } else {
            Err(UriError::BadId)
        }
    }

    pub const fn kind(&self) -> Kind {
        self.kind
    }

    pub fn id(&self) -> &str {
        str::from_utf8(&self.id).expect("checked to be ASCII when created")
    }

    /// The public web page, for "Copy link" and for opening the item in Spotify.
    pub fn web_url(&self) -> String {
        format!(
            "https://open.spotify.com/{}/{}",
            self.kind.as_str(),
            self.id()
        )
    }
}

/// Reads `spotify:track:...` as well as links copied from a browser or a phone.
impl FromStr for Uri {
    type Err = UriError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        if let Some(rest) = text.strip_prefix("spotify:") {
            let (kind, id) = rest.split_once(':').ok_or(UriError::UnknownKind)?;
            return Self::new(Kind::parse(kind).ok_or(UriError::UnknownKind)?, id);
        }
        let path = ["https://", "http://", ""]
            .iter()
            .find_map(|scheme| text.strip_prefix(scheme)?.strip_prefix("open.spotify.com/"))
            .ok_or(UriError::NotALink)?;
        let path = path.split(['?', '#']).next().unwrap_or_default();
        // Localised links have one more part in front: /intl-de/track/...
        let mut parts = path
            .split('/')
            .filter(|part| !part.is_empty() && !part.starts_with("intl-"));
        let kind = parts
            .next()
            .and_then(Kind::parse)
            .ok_or(UriError::UnknownKind)?;
        Self::new(kind, parts.next().ok_or(UriError::BadId)?)
    }
}

impl fmt::Display for Uri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "spotify:{}:{}", self.kind.as_str(), self.id())
    }
}

impl fmt::Debug for Uri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Serialize for Uri {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Uri {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = std::borrow::Cow::<str>::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdefABCDEF";

    #[test]
    fn reads_every_way_people_share_links() {
        let expected = Uri::new(Kind::Track, ID).unwrap();
        for text in [
            format!("spotify:track:{ID}"),
            format!("https://open.spotify.com/track/{ID}"),
            format!("https://open.spotify.com/track/{ID}?si=abc&context=x#top"),
            format!("https://open.spotify.com/intl-de/track/{ID}/"),
            format!("  open.spotify.com/track/{ID}\n"),
        ] {
            assert_eq!(text.parse::<Uri>(), Ok(expected), "{text}");
        }
    }

    #[test]
    fn says_what_is_wrong_with_other_text() {
        let error = |text: &str| text.parse::<Uri>().unwrap_err();
        assert_eq!(error("rainy day songs"), UriError::NotALink);
        assert_eq!(error("https://example.com/track/x"), UriError::NotALink);
        assert_eq!(
            error(&format!("https://evil.example/open.spotify.com/track/{ID}")),
            UriError::NotALink
        );
        assert_eq!(error("spotify:user:someone"), UriError::UnknownKind);
        assert_eq!(
            error("https://open.spotify.com/concert/x"),
            UriError::UnknownKind
        );
        assert_eq!(error("spotify:track:short"), UriError::BadId);
        assert_eq!(
            error("spotify:track:0123456789abcdefABCDE/"),
            UriError::BadId
        );
        assert_eq!(error("https://open.spotify.com/album"), UriError::BadId);
    }

    #[test]
    fn round_trips_for_every_kind() {
        for kind in Kind::ALL {
            let uri = Uri::new(kind, ID).unwrap();
            assert_eq!(uri.to_string().parse(), Ok(uri));
            assert_eq!(uri.web_url().parse(), Ok(uri));
            let json = serde_json::to_string(&uri).unwrap();
            assert_eq!(serde_json::from_str::<Uri>(&json).unwrap(), uri);
        }
        assert_eq!(size_of::<Uri>(), 23);
    }
}
