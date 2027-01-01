//! Turns Spotify's messages into Rustle's own types.

use std::sync::Arc;

use librespot_core::SpotifyId;
use librespot_protocol::metadata::{self as wire, album::Type};
use librespot_protocol::playlist4_external::{MetaItem, SelectedListContent};
use rustle_core::{AlbumKind, AlbumRef, ArtistRef, Folder, Image, Kind, Length, Playlist, ReleaseDate, Track, Uri};

pub fn uri(kind: Kind, gid: &[u8]) -> Option<Uri> {
    Uri::new(kind, &SpotifyId::from_raw(gid).ok()?.to_base62()).ok()
}

fn picture(file: &[u8]) -> Option<Arc<str>> {
    let name: String = file.iter().map(|byte| format!("{byte:02x}")).collect();
    (!name.is_empty()).then(|| format!("https://i.scdn.co/image/{name}").into())
}

pub fn images(pictures: &[wire::Image]) -> Arc<[Image]> {
    let image = |picture_: &wire::Image| {
        let width = match picture_.width() {
            1.. => picture_.width() as u32,
            _ => match picture_.size() {
                wire::image::Size::SMALL => 64,
                wire::image::Size::DEFAULT => 300,
                wire::image::Size::LARGE | wire::image::Size::XLARGE => 640,
            },
        };
        Some(Image { url: picture(picture_.file_id())?, width })
    };
    pictures.iter().filter_map(image).collect()
}

fn artists(artists: &[wire::Artist]) -> Arc<[ArtistRef]> {
    let artist = |artist: &wire::Artist| ArtistRef { uri: uri(Kind::Artist, artist.gid()), name: artist.name().into() };
    artists.iter().map(artist).collect()
}

/// `None` if nothing but its id is known.
pub fn artist(artist: &wire::Artist) -> Option<rustle_core::Artist> {
    let portraits =
        if artist.portrait_group.image.is_empty() { &artist.portrait } else { &artist.portrait_group.image };
    let name = Some(artist.name()).filter(|name| !name.is_empty())?;
    Some(rustle_core::Artist { uri: uri(Kind::Artist, artist.gid())?, name: name.into(), images: images(portraits) })
}

fn released(date: &wire::Date) -> Option<ReleaseDate> {
    let part = |value: i32, max: i32| u8::try_from(value).ok().filter(|_| value <= max).unwrap_or(0);
    let year = u16::try_from(date.year()).ok().filter(|&year| year > 0)?;
    Some(ReleaseDate { year, month: part(date.month(), 12), day: part(date.day(), 31) })
}

pub fn album(album: &wire::Album) -> AlbumRef {
    let covers = if album.cover_group.image.is_empty() { &album.cover } else { &album.cover_group.image };
    AlbumRef {
        uri: uri(Kind::Album, album.gid()),
        name: album.name().into(),
        kind: match album.type_() {
            Type::SINGLE | Type::EP => AlbumKind::Single,
            Type::COMPILATION => AlbumKind::Compilation,
            _ => AlbumKind::Album,
        },
        artists: artists(&album.artist),
        released: album.date.as_ref().and_then(released),
        images: images(covers),
    }
}

pub fn track(track: &wire::Track, country: &str) -> Option<Track> {
    let blocked = |track: &wire::Track| track.restriction.iter().any(|restriction| blocks(restriction, country));
    // A song that is not licensed here is often replaced by the same song from another release.
    let playable = !blocked(track) || track.alternative.iter().any(|other| !blocked(other));
    Some(Track {
        uri: uri(Kind::Track, track.gid())?,
        name: track.name().into(),
        artists: artists(&track.artist),
        album: Arc::new(album(track.album.get_or_default())),
        length: Length(track.duration().max(0) as u32),
        disc: track.disc_number().clamp(0, 999) as u16,
        number: track.number().clamp(0, 9999) as u16,
        explicit: track.explicit(),
        playable,
    })
}

/// Country lists are two-letter codes in a row, without anything between them.
fn blocks(restriction: &wire::Restriction, country: &str) -> bool {
    let named = |list: &str| list.as_bytes().chunks(2).any(|code| code == country.as_bytes());
    if country.is_empty() {
        return false;
    }
    (restriction.has_countries_forbidden() && named(restriction.countries_forbidden()))
        || (restriction.has_countries_allowed() && !named(restriction.countries_allowed()))
}

/// The name in the address of a folder.
fn folder_name(text: &str) -> String {
    decoded(&text.replace('+', " "))
}

/// Turns `%20` back into a space, and so on.
pub fn decoded(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        let code = after.get(..2).and_then(|code| u8::from_str_radix(std::str::from_utf8(code).ok()?, 16).ok());
        rest = match (first, code) {
            (b'%', Some(byte)) => {
                bytes.push(byte);
                &after[2..]
            }
            _ => {
                bytes.push(*first);
                after
            }
        };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The listener's playlists in their own order. `open` holds the folders that have begun
/// and not ended yet, because one can go on in the next part of the list.
pub fn playlists(list: &SelectedListContent, listener: &str, open: &mut Vec<Folder>) -> Vec<Playlist> {
    let nothing = MetaItem::new();
    let playlist = |(index, item): (usize, &librespot_protocol::playlist4_external::Item)| {
        if let Some(folder) = item.uri().strip_prefix("spotify:start-group:") {
            let (id, name) = folder.split_once(':').unwrap_or((folder, "Folder"));
            open.push(Folder { id: id.into(), name: folder_name(name).into() });
        } else if item.uri().starts_with("spotify:end-group:") {
            open.pop();
        }
        let uri: Uri = item.uri().parse().ok().filter(|uri: &Uri| uri.kind() == Kind::Playlist)?;
        let about = list.contents.meta_items.get(index).unwrap_or(&nothing);
        // A deleted playlist stays in the list, without a name.
        let name = Some(about.attributes.name()).filter(|name| !name.is_empty())?;
        let owned = about.owner_username() == listener;
        Some(Playlist {
            uri,
            owned,
            folders: open.as_slice().into(),
            editable: owned || about.capabilities.can_edit_items(),
            name: name.into(),
            description: about.attributes.description().into(),
            owner_id: about.owner_username().into(),
            owner_name: about.owner_username().into(),
            images: playlist_images(&about.attributes),
            total: about.length().max(0) as u32,
            public: item.attributes.public(),
            collaborative: about.attributes.collaborative(),
            snapshot: "".into(),
        })
    };
    list.contents.items.iter().enumerate().filter_map(playlist).collect()
}

pub fn playlist_images(attributes: &librespot_protocol::playlist4_external::ListAttributes) -> Arc<[Image]> {
    let width = |name: &str| match name {
        "small" => 60,
        "large" | "xlarge" => 640,
        _ => 300,
    };
    let sized: Arc<[Image]> = attributes
        .picture_size
        .iter()
        .filter(|picture| picture.url().starts_with("https://"))
        .map(|picture| Image { url: picture.url().into(), width: width(picture.target_name()) })
        .collect();
    if !sized.is_empty() {
        return sized;
    }
    picture(attributes.picture()).map(|url| Image { url, width: 300 }).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use librespot_protocol::playlist4_external::Item;

    fn restricted(allowed: Option<&str>, forbidden: Option<&str>) -> wire::Restriction {
        let mut restriction = wire::Restriction::new();
        if let Some(list) = allowed {
            restriction.set_countries_allowed(list.into());
        }
        if let Some(list) = forbidden {
            restriction.set_countries_forbidden(list.into());
        }
        restriction
    }

    #[test]
    fn knows_where_a_song_may_be_played() {
        assert!(!blocks(&restricted(Some("SEGB"), None), "GB"));
        // "EG" only appears across two codes.
        assert!(blocks(&restricted(Some("SEGB"), None), "EG"));
        assert!(blocks(&restricted(None, Some("SEGB")), "SE"));
        assert!(blocks(&restricted(Some(""), None), "SE"));
        assert!(!blocks(&restricted(Some(""), None), ""));
    }

    #[test]
    fn converts_a_song() {
        let mut song = wire::Track::new();
        song.set_name("Paper Lanterns".into());
        assert!(track(&song, "SE").is_none(), "a song without an id cannot be played");
        song.set_gid(vec![7; 16]);
        song.set_duration(187_000);
        song.restriction.push(restricted(Some("US"), None));
        assert!(!track(&song, "SE").unwrap().playable);
        song.alternative.push(wire::Track::new());
        let song = track(&song, "SE").unwrap();
        assert!(song.playable);
        assert_eq!((&*song.name, song.length.to_string()), ("Paper Lanterns", "3:07".into()));
    }

    #[test]
    fn lists_playlists_with_their_folders_and_without_deleted_ones() {
        let mut list = SelectedListContent::new();
        let contents = list.contents.mut_or_insert_default();
        let id = |letter: &str| format!("spotify:playlist:{}", letter.repeat(22));
        for (uri, name) in [
            ("spotify:start-group:1:Late+N%C3%A4chte%".to_owned(), "x"),
            (id("a"), "Rain on tin"),
            (id("b"), ""),
            ("spotify:end-group:1".to_owned(), ""),
            (id("c"), "Slow trains"),
        ] {
            let mut item = Item::new();
            item.set_uri(uri);
            contents.items.push(item);
            let mut about = MetaItem::new();
            about.set_owner_username(if name == "Slow trains" { "me" } else { "somebody" }.into());
            about.attributes.mut_or_insert_default().set_name(name.into());
            contents.meta_items.push(about);
        }
        let mut open = Vec::new();
        let found = playlists(&list, "me", &mut open);
        assert!(open.is_empty());
        assert_eq!(&*found[0].folders[0].name, "Late Nächte%");
        assert!(found[1].folders.is_empty());
        let mine: Vec<_> = found.iter().map(|playlist| (playlist.owned, playlist.editable)).collect();
        assert_eq!(mine, [(false, false), (true, true)]);
        let names: Vec<_> = found.iter().map(|playlist| playlist.name.to_string()).collect();
        assert_eq!(names, ["Rain on tin", "Slow trains"]);
    }
}
