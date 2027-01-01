//! Play counts and listeners, which Spotify only tells through the service behind its
//! own pages, and the sound settings it keeps for each player.

use bytes::Bytes;
use http::{Method, Request, header};
use librespot_core::{Error, Session};
use rustle_core::tuning::{Loudness, Quality, Tuning};
use rustle_core::{Kind, Uri};
use serde_json::{Value, json};

use crate::reader::{Answer, unreadable, within};
use crate::{Reach, Span};

pub const PAGES: &str = "https://api-partner.spotify.com/pathfinder/v2/query";
/// Spotify knows its questions by these fingerprints. If it changes one, the counts stay
/// away and everything else keeps working.
const ALBUM: &str = "b9bfabef66ed756e5e13f68a942deb60bd4125ec1f1be8cc42769dc0259b4b10";
const ARTIST: &str = "4bc52527bb77a5f8bbb9afe491e9aa725698d29ab73bff58d49169ee29800167";
const FAVOURITES: &str = "61b7353d3625780022dbc63d459eb64cd609e7e5e2a820f9160d65030efe2e15";
const PORTION: usize = 50;
const MOST_SONGS: usize = 400;

type Plays = Vec<(Uri, u64)>;

pub const JSON: &str = "application/json";

/// Sends a request once. The library underneath would repeat it by itself.
pub async fn send(
    session: &Session,
    method: Method,
    address: &str,
    kind: &'static str,
    body: Bytes,
) -> Result<Bytes, Error> {
    let request = prepared(session, method, address, kind, body).await?;
    session.http_client().request_body(request).await
}

/// A request with everything that proves who asks. Getting that may fail too, but then
/// nothing was sent.
pub async fn prepared(
    session: &Session,
    method: Method,
    address: &str,
    kind: &'static str,
    body: Bytes,
) -> Result<Request<Bytes>, Error> {
    let token = session.login5().auth_token().await?.access_token;
    let client = session.spclient().client_token().await?;
    let request = request(method, address, kind, &body)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header("client-token", client);
    Ok(request.body(body)?)
}

fn request(method: Method, address: &str, kind: &'static str, body: &Bytes) -> http::request::Builder {
    let request = Request::builder()
        .method(method)
        .uri(address)
        .header(header::ACCEPT, if kind.starts_with("image/") { JSON } else { kind })
        // The library is silent about it when there is nothing to send, and then a server may
        // refuse the request.
        .header(header::CONTENT_LENGTH, body.len());
    // Nothing is of no kind. Spotify's own app does not name one either.
    if body.is_empty() { request } else { request.header(header::CONTENT_TYPE, kind) }
}

async fn post(session: &Session, address: &str, body: &Value) -> Answer<Bytes> {
    within(send(session, Method::POST, address, JSON, body.to_string().into())).await
}

/// What to send to the service behind Spotify's pages.
pub fn question(name: &str, fingerprint: &str, about: &Value) -> Value {
    json!({
        "operationName": name,
        "variables": about,
        "extensions": { "persistedQuery": { "version": 1, "sha256Hash": fingerprint } },
    })
}

async fn page(session: &Session, name: &str, fingerprint: &str, about: Value) -> Answer<Value> {
    let answer = post(session, PAGES, &question(name, fingerprint, &about)).await?;
    serde_json::from_slice(&answer).map_err(unreadable)
}

/// The reach of an artist, and their popular songs in order.
pub async fn artist(session: &Session, uri: Uri) -> Answer<(Reach, Plays)> {
    let about = json!({ "uri": uri.to_string(), "locale": "", "includePrerelease": true });
    let answer = page(session, "queryArtistOverview", ARTIST, about).await?;
    Ok(read_artist(&answer))
}

pub async fn album(session: &Session, uri: Uri) -> Answer<Plays> {
    let mut all = Plays::new();
    for from in (0..MOST_SONGS).step_by(PORTION) {
        let about = json!({ "uri": uri.to_string(), "locale": "", "offset": from, "limit": PORTION });
        let answer = page(session, "getAlbum", ALBUM, about).await?;
        let songs = &answer["data"]["albumUnion"]["tracksV2"];
        all.extend(plays(songs));
        if from + PORTION >= songs["totalCount"].as_u64().unwrap_or(0) as usize {
            break;
        }
    }
    Ok(all)
}

/// The songs and artists that the listener played most, the first one most of all.
pub async fn favourites(session: &Session, span: Span) -> Answer<(Vec<Uri>, Vec<Uri>)> {
    let range = match span {
        Span::Weeks => "SHORT_TERM",
        Span::Months => "MID_TERM",
        Span::Years => "LONG_TERM",
    };
    let mut found = (Vec::new(), Vec::new());
    // Nobody knows how many Spotify gives at once, so fewer are asked for if it refuses.
    for limit in [50, 20, 10] {
        let input = json!({ "offset": 0, "limit": limit, "sortBy": "AFFINITY", "timeRange": range });
        let about = json!({
            "includeTopTracks": true, "topTracksInput": input,
            "includeTopArtists": true, "topArtistsInput": input,
        });
        found = read_favourites(&page(session, "userTopContent", FAVOURITES, about).await?);
        if !found.0.is_empty() || !found.1.is_empty() {
            break;
        }
    }
    Ok(found)
}

fn read_favourites(answer: &Value) -> (Vec<Uri>, Vec<Uri>) {
    let profile = &answer["data"]["me"]["profile"];
    let list = |name: &str, kind: Kind| {
        let uri = |item: &Value| {
            let places = [&item["data"]["uri"], &item["uri"], &item["entity"]["data"]["uri"]];
            let uri = places.into_iter().find_map(|place| place.as_str()?.parse::<Uri>().ok())?;
            Some(uri).filter(|uri| uri.kind() == kind)
        };
        profile[name]["items"].as_array().into_iter().flatten().filter_map(uri).collect()
    };
    (list("topTracks", Kind::Track), list("topArtists", Kind::Artist))
}

/// Large numbers arrive as text.
fn count(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn plays(list: &Value) -> Plays {
    let song = |row: &Value| {
        let song: Uri = row["track"]["uri"].as_str()?.parse().ok()?;
        Some((song, count(&row["track"]["playcount"])?)).filter(|(song, _)| song.kind() == Kind::Track)
    };
    list["items"].as_array().into_iter().flatten().filter_map(song).collect()
}

fn read_artist(answer: &Value) -> (Reach, Plays) {
    let artist = &answer["data"]["artistUnion"];
    let stats = &artist["stats"];
    let reach = Reach {
        monthly: count(&stats["monthlyListeners"]),
        followers: count(&stats["followers"]),
        rank: count(&stats["worldRank"]).filter(|rank| *rank > 0),
    };
    (reach, plays(&artist["discography"]["topTracks"]))
}

/// Does what the menu of a device in Spotify's apps does, for this one device.
pub async fn store(session: &Session, device: &str, tuning: &Tuning) -> Answer<()> {
    const SERVICE: &str = "playback-settings/spotify.playbacksettings.PlaybackSettingsService/WriteDeviceValue";
    let server = within(session.spclient().base_url()).await?;
    // Apart from each other, so that one part still counts if Spotify refuses the other.
    let mut result = Ok(());
    for fields in [fields(tuning), blending(tuning)] {
        let body = json!({ "device_descriptor": { "device_id": device }, "field": fields });
        result = result.and(post(session, &format!("{server}/{SERVICE}"), &body).await.map(drop));
    }
    result
}

/// How loud songs are, and how one turns into the next.
fn blending(tuning: &Tuning) -> Vec<Value> {
    let level = match tuning.loudness {
        Loudness::Quiet => 0,
        Loudness::Normal => 1,
        Loudness::Loud => 2,
    };
    let mut fields = vec![
        json!({ "id": "NORMALIZE_LEVEL", "value": { "int_value": level } }),
        json!({ "id": "CROSSFADE", "value": { "bool_value": tuning.overlap() > 0 } }),
    ];
    if tuning.overlap() > 0 {
        fields.push(json!({ "id": "CROSSFADE_DURATION_MS", "value": { "int_value": tuning.overlap() } }));
    }
    fields
}

fn fields(tuning: &Tuning) -> Vec<Value> {
    const GAINS: [&str; 6] = ["LOW_SHELF", "LOW_PEAK", "LOW_MID_PEAK", "HIGH_MID_PEAK", "HIGH_PEAK", "HIGH_SHELF"];
    let level = match tuning.quality {
        Quality::Auto => 0,
        Quality::Normal => 2,
        Quality::High => 3,
        Quality::VeryHigh => 4,
        Quality::Lossless => 6,
    };
    let mut fields = vec![
        json!({ "id": "AUDIO_QUALITY", "value": { "int_value": level } }),
        json!({ "id": "NORMALIZE", "value": { "bool_value": tuning.same_loudness } }),
        json!({ "id": "EQUALIZER_ENABLED", "value": { "bool_value": tuning.equalizer } }),
    ];
    let gain =
        |(name, gain): (&str, f32)| json!({ "id": format!("EQUALIZER_{name}_GAIN"), "value": { "float_value": gain } });
    fields.extend(GAINS.into_iter().zip(tuning.gains()).map(gain));
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_says_what_it_brings() {
        let headers = |kind, body: &'static str| {
            let request = request(Method::POST, "https://example.com/a", kind, &Bytes::from_static(body.as_bytes()));
            let request = request.body(()).unwrap();
            [header::CONTENT_LENGTH, header::CONTENT_TYPE, header::ACCEPT]
                .map(|name| request.headers().get(name).map(|value| value.to_str().unwrap().to_owned()))
        };
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(headers(JSON, "{}"), [some("2"), some(JSON), some(JSON)]);
        assert_eq!(headers("image/jpeg", "abc"), [some("3"), some("image/jpeg"), some(JSON)]);
        assert_eq!(headers(JSON, ""), [some("0"), None, some(JSON)], "also that it brings nothing");
    }

    /// Asks a server on this PC, because the library has its own opinion about headers.
    #[test]
    fn the_library_sends_it_like_that() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/a", server.local_addr().unwrap());
        let seen = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut seen = Vec::new();
            while !seen.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                seen.extend(byte);
            }
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").unwrap();
            String::from_utf8(seen).unwrap().to_lowercase()
        });
        let nothing = Bytes::new();
        let request = request(Method::POST, &address, JSON, &nothing).body(nothing).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let answer = runtime.block_on(async {
            librespot_core::http_client::HttpClient::new(None).request_body(request).await.unwrap()
        });
        let seen = seen.join().unwrap();
        assert_eq!(answer, "ok");
        assert!(seen.starts_with("post /a http/1.1\r\n") && seen.contains("\r\ncontent-length: 0\r\n"), "{seen}");
        assert!(!seen.contains("content-type"), "{seen}");
    }

    #[test]
    fn reads_listeners_and_plays() {
        let id = "1".repeat(22);
        let answer = json!({ "data": { "artistUnion": {
            "stats": { "monthlyListeners": 81234, "followers": "52", "worldRank": 0 },
            "discography": { "topTracks": { "items": [
                { "track": { "uri": format!("spotify:track:{id}"), "playcount": "10808862" } },
                { "track": { "uri": format!("spotify:episode:{id}"), "playcount": "3" } },
                { "track": { "uri": format!("spotify:track:{id}") } },
                { "uid": "x" },
            ] } },
        } } });
        let (reach, plays) = read_artist(&answer);
        assert_eq!(reach, Reach { monthly: Some(81234), followers: Some(52), rank: None });
        assert_eq!(plays.iter().map(|(_, count)| *count).collect::<Vec<_>>(), [10_808_862]);
        assert_eq!(read_artist(&json!({ "errors": [] })), (Reach::default(), Vec::new()));
    }

    #[test]
    fn reads_what_the_listener_likes_most() {
        let id = |letter: &str| letter.repeat(22);
        let entity = |kind: &str, letter: &str| json!({ "data": { "uri": format!("spotify:{kind}:{}", id(letter)) } });
        let answer = json!({ "data": { "me": { "profile": {
            "topTracks": { "items": [entity("track", "a"), entity("episode", "b"), { "data": null }, entity("track", "c")] },
            "topArtists": { "items": [entity("artist", "d")] },
        } } } });
        let (songs, artists) = read_favourites(&answer);
        assert_eq!(songs.iter().map(|uri| uri.id().to_owned()).collect::<Vec<_>>(), [id("a"), id("c")]);
        assert_eq!((artists.len(), artists[0].kind()), (1, Kind::Artist));
        assert_eq!(read_favourites(&json!({ "errors": [{}] })), (Vec::new(), Vec::new()));
    }

    #[test]
    fn names_every_setting() {
        let tuning = Tuning { quality: Quality::Lossless, equalizer: true, bands: [2.5; 6], ..Tuning::default() };
        let fields = fields(&tuning);
        assert_eq!(fields.len(), 9);
        assert_eq!(fields[0]["value"]["int_value"], 6);
        assert_eq!(fields[3], json!({ "id": "EQUALIZER_LOW_SHELF_GAIN", "value": { "float_value": 2.5 } }));
    }
}
