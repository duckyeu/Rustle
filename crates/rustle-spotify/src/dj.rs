//! Spotify's DJ. Spotify picks the songs, writes what he says about them and lends him a
//! voice. Rustle asks for one after the other, and plays them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http::{Method, header};
use librespot_core::Session;
use protobuf::CodedOutputStream;
use rustle_core::{Kind, Track, Uri};
use serde_json::Value;
use tokio::time::timeout;

use crate::reader::{Answer, explain, tracks, unreadable, within};
use crate::stats::{JSON, prepared, send};

/// Looks like a playlist, but only leads to where the DJ is.
const DJ: &str = "spotify:playlist:37i9dQZF1EYkqdzj48dyYq";
/// No answer about the DJ may lead anywhere else.
const PLACE: &str = "/lexicon-session-provider/";
/// The music does not wait any longer for what he says.
const VOICE_PATIENCE: Duration = Duration::from_secs(8);
/// A visit of his that has just begun may take a moment to have songs.
const MOMENT: Duration = Duration::from_millis(1200);
/// Recordings are a few hundred kilobytes.
const LARGEST: usize = 8 * 1024 * 1024;

/// Something the DJ says.
#[derive(Debug, Clone, PartialEq)]
pub struct Talk {
    /// To read along.
    pub text: Arc<str>,
    /// How loud the recording is on average and at most, in decibels.
    pub loudness: f32,
    pub peak: f32,
    /// The words with notes on how to say them.
    script: Arc<str>,
    voice: i32,
    /// Who makes the voice.
    maker: i32,
}

impl Talk {
    /// For the demo and for tests, which never ask Spotify for a recording.
    pub fn invented(text: &str) -> Self {
        Self { text: text.into(), loudness: -16.0, peak: -3.0, script: text.into(), voice: 1, maker: 6 }
    }
}

/// A song that the DJ has picked.
#[derive(Debug, Clone)]
pub struct Pick {
    pub track: Track,
    /// Said before it when it is its turn.
    pub intro: Option<Talk>,
    /// Said instead if the listener wanted something else.
    pub jump: Option<Talk>,
    /// Said after it.
    pub outro: Option<Talk>,
}

/// A few songs that belong together.
#[derive(Debug, Clone, Default)]
pub struct DjSet {
    pub picks: Vec<Pick>,
    /// Leads to the next set.
    pub next: Option<Arc<str>>,
}

/// What the DJ wants to play. Without `after`, which comes with every set, he starts with a
/// new one that has none of the songs in `heard`.
pub async fn set(session: &Session, after: Option<&str>, heard: &HashSet<Uri>) -> Answer<DjSet> {
    let page = match after {
        Some(after) => alone(look(session, after).await?),
        None => fresh(session, heard).await?,
    };
    let plans = plans(&page);
    let songs: Vec<Uri> = plans.iter().map(|plan| plan.song).collect();
    let known: HashMap<Uri, Track> =
        tracks(session, &songs).await?.into_iter().map(|track| (track.uri, track)).collect();
    let picks = plans.into_iter().filter_map(|Plan { song, intro, jump, outro }| {
        let track = known.get(&song).filter(|track| track.playable)?.clone();
        Some(Pick { track, intro, jump, outro })
    });
    let picks: Vec<Pick> = picks.collect();
    if picks.is_empty() {
        return Err("Spotify's DJ has no songs right now.".into());
    }
    Ok(DjSet { picks, next: next(&page).map(Into::into) })
}

/// The DJ stays for hours, and Spotify keeps every set of that time. Nobody knows which of
/// them were heard, maybe on a phone, so he is asked for one more.
async fn fresh(session: &Session, heard: &HashSet<Uri>) -> Answer<Value> {
    let shell = within(session.spclient().get_context(DJ)).await?;
    let place = shell.metadata.get("lexicon_context_url").ok_or("Spotify has no DJ for this account.")?;
    let mut visit = look(session, place).await?;
    for _ in 0..3 {
        if pages(&visit).iter().any(|page| !plans(page).is_empty()) {
            break;
        }
        tokio::time::sleep(MOMENT).await;
        visit = look(session, place).await?;
    }
    let last = pages(&visit).last().cloned().unwrap_or_default();
    let Some(next) = next(&last).filter(|_| !is_greeting(&visit, heard)) else { return Ok(latest(last)) };
    let page = look(session, next).await.map(alone).ok().filter(|page| !plans(page).is_empty());
    Ok(page.unwrap_or_else(|| latest(last)))
}

/// More of a visit comes as a page alone, but nobody promises that it stays like this.
fn alone(answer: Value) -> Value {
    pages(&answer).last().cloned().unwrap_or(answer)
}

/// Only his latest set. There may be hours of songs before it.
fn latest(mut page: Value) -> Value {
    if let Some(tracks) = page.get_mut("tracks").and_then(Value::as_array_mut) {
        let is_start = |entry: &Value| talk(&entry["metadata"], "intro").is_some();
        let start = tracks.iter().rposition(is_start).unwrap_or(0);
        tracks.drain(..start);
    }
    page
}

fn pages(visit: &Value) -> &[Value] {
    visit["pages"].as_array().map_or(&[], Vec::as_slice)
}

/// Whether he has just come. Then there is only the set in which he says hello.
fn is_greeting(visit: &Value, heard: &HashSet<Uri>) -> bool {
    let [page] = pages(visit) else { return false };
    let plans = plans(page);
    plans.iter().filter(|plan| plan.intro.is_some()).count() == 1
        && !plans.iter().any(|plan| heard.contains(&plan.song))
}

async fn look(session: &Session, place: &str) -> Answer<Value> {
    let path = path(place).ok_or_else(|| unreadable(()))?;
    let address = format!("{}{path}", within(session.spclient().base_url()).await?);
    let ask = || within(send(session, Method::GET, &address, JSON, Bytes::new()));
    // Without an answer he does not come at all, so one hiccup does not count.
    let answer = match ask().await {
        Ok(answer) => answer,
        Err(_) => {
            tokio::time::sleep(MOMENT).await;
            ask().await?
        }
    };
    serde_json::from_slice(&answer).map_err(unreadable)
}

fn path(place: &str) -> Option<&str> {
    place.strip_prefix("hm:/").filter(|path| path.starts_with(PLACE) && !path.contains(".."))
}

fn next(page: &Value) -> Option<&str> {
    page["next_page_url"].as_str().or_else(|| page["nextPageUrl"].as_str()).filter(|next| !next.is_empty())
}

/// A song of which only the address is known so far.
struct Plan {
    song: Uri,
    intro: Option<Talk>,
    jump: Option<Talk>,
    outro: Option<Talk>,
}

fn plans(page: &Value) -> Vec<Plan> {
    let plan = |entry: &Value| {
        let song = entry["uri"].as_str()?.parse().ok().filter(|uri: &Uri| uri.kind() == Kind::Track)?;
        let [intro, jump, outro] = ["intro", "jump", "outro"].map(|moment| talk(&entry["metadata"], moment));
        Some(Plan { song, intro, jump, outro })
    };
    page["tracks"].as_array().into_iter().flatten().filter_map(plan).collect()
}

/// What he says at one moment. Spotify describes the voice even if there are no words.
fn talk(about: &Value, moment: &str) -> Option<Talk> {
    let note = |name: &str| about[&*format!("narration.{moment}.{name}")].as_str().unwrap_or_default();
    let level =
        |name: &str, usual: f32| note(name).parse().ok().filter(|level| (-60.0..=6.0).contains(level)).unwrap_or(usual);
    let text = words(note("ssml"));
    (!text.is_empty()).then(|| Talk {
        text: text.into(),
        loudness: level("loudness", -16.0),
        peak: level("true_peak", -3.0),
        script: note("ssml").into(),
        voice: voice(note("voice")),
        maker: maker(note("tts_provider")),
    })
}

/// Spotify gets new voices all the time, so their number counts and not a list of them.
fn voice(name: &str) -> i32 {
    name.strip_prefix("VOICE").and_then(|number| number.parse().ok()).filter(|number| *number > 0).unwrap_or(1)
}

/// Another one does not know the voice, and then there is no recording.
fn maker(name: &str) -> i32 {
    match name {
        "CLOUD_TTS" => 1,
        "READSPEAKER" => 2,
        "POLLY" => 3,
        "WELL_SAID" => 4,
        "SONANTIC_DEPRECATED" => 5,
        "OPENAI" => 7,
        "SONANTIC_LARGE" => 8,
        "ELEVEN_LABS_DEPRECATED" => 9,
        "ADS_PUBLIC" => 10,
        // SONANTIC_FAST, the usual one.
        _ => 6,
    }
}

/// A script without the notes for the voice.
fn words(script: &str) -> String {
    let (mut text, mut rest) = (String::new(), script);
    while let Some((before, note)) = rest.split_once('<') {
        text.push_str(before);
        let Some((note, after)) = note.split_once('>') else {
            rest = "";
            break;
        };
        // Only a pause separates words, but a note about how to say one is right inside it.
        let name = note.trim_start_matches('/').split([' ', '/']).next();
        if matches!(name, Some("break" | "p" | "s")) {
            text.push(' ');
        }
        rest = after;
    }
    text.push_str(rest);
    let mut words = String::new();
    for word in unescaped(&text).split_whitespace() {
        if !words.is_empty() && !word.starts_with(['.', ',', '!', '?', ';', ':']) {
            words.push(' ');
        }
        words.push_str(word);
    }
    words
}

fn unescaped(text: &str) -> String {
    let (mut plain, mut rest) = (String::new(), text);
    while let Some((before, code)) = rest.split_once('&') {
        plain.push_str(before);
        let is_code = |name: &str| name.len() < 9 && name.chars().all(|c| c == '#' || c.is_ascii_alphanumeric());
        let Some((name, after)) = code.split_once(';').filter(|(name, _)| is_code(name)) else {
            plain.push('&');
            rest = code;
            continue;
        };
        let number = name.strip_prefix('#').and_then(|number| match number.strip_prefix(['x', 'X']) {
            Some(number) => u32::from_str_radix(number, 16).ok(),
            None => number.parse().ok(),
        });
        let letter = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => number.and_then(char::from_u32),
        };
        plain.extend(letter);
        rest = after;
    }
    plain + rest
}

/// The language a script is written in, like `de-DE`.
fn language(script: &str) -> Option<&str> {
    let (_, after) = script.split_once("xml:lang=")?;
    let quote = after.chars().next().filter(|quote| matches!(quote, '"' | '\''))?;
    after[1..].split_once(quote).map(|(language, _)| language)
}

/// A line of the DJ as an MP3 file, made for this listener.
pub async fn recording(session: &Session, talk: &Talk) -> Answer<Arc<[u8]>> {
    let late = |_| Err("Spotify did not answer in time.".into());
    timeout(VOICE_PATIENCE, record(session, talk)).await.unwrap_or_else(late)
}

async fn record(session: &Session, talk: &Talk) -> Answer<Arc<[u8]>> {
    let address = format!("{}/client-tts/v1/fulfill", within(session.spclient().base_url()).await?);
    let order = order(talk).map_err(unreadable)?;
    let request = prepared(session, Method::POST, &address, "application/x-protobuf", order.into()).await;
    let mut request = request.map_err(|error| explain(&error))?;
    // What it leads to is no message like the question.
    request.headers_mut().remove(header::ACCEPT);
    // The answer only says where the recording is. Everything else in the library takes that
    // for a failure.
    let answer = session.http_client().request_fut(request).map_err(|error| explain(&error))?.await;
    let answer = answer.map_err(|_| "Spotify could not be reached.")?;
    let place = answer.headers().get(header::LOCATION).and_then(|place| place.to_str().ok());
    let place = place.filter(|place| is_spotifys(place)).ok_or_else(|| {
        let status = answer.status().as_u16();
        format!("Spotify has no recording of this line ({status}).")
    })?;
    let file = within(session.spclient().request_url(place)).await?;
    if file.is_empty() || file.len() > LARGEST { Err(unreadable(())) } else { Ok((&*file).into()) }
}

fn is_spotifys(address: &str) -> bool {
    let host = address.strip_prefix("https://").and_then(|rest| rest.split(['/', '?', '#']).next()).unwrap_or_default();
    [".spotifycdn.com", ".scdn.co", ".spotify.com"].iter().any(|end| host.ends_with(end))
}

fn order(talk: &Talk) -> protobuf::Result<Vec<u8>> {
    const MP3: i32 = 5;
    const SAMPLES: i32 = 44_100;
    let mut request = Vec::new();
    let mut writer = CodedOutputStream::vec(&mut request);
    writer.write_string(2, &talk.script)?;
    writer.write_enum(3, MP3)?;
    // The usual voice takes any script for English.
    if let Some(language) = language(&talk.script).filter(|language| !language.starts_with("en")) {
        writer.write_string(4, language)?;
    }
    writer.write_enum(5, talk.voice)?;
    writer.write_enum(6, talk.maker)?;
    writer.write_int32(7, SAMPLES)?;
    writer.flush()?;
    drop(writer);
    Ok(request)
}

#[cfg(test)]
mod tests {
    use http::StatusCode;
    use librespot_core::http_client::HttpClient;
    use serde_json::json;

    use super::*;

    fn song(letter: char) -> String {
        format!("spotify:track:{}", letter.to_string().repeat(22))
    }

    #[test]
    fn reads_what_he_plays_and_says() {
        let page = json!({
            "next_page_url": "hm://lexicon-session-provider/context-resolve/v2/session/1?previousSegmentId=a",
            "tracks": [
                { "uri": song('a'), "metadata": {
                    "narration.intro.ssml": "<speak xml:lang=\"en-US\">Evening.<break time=\"200ms\"/>Rain on tin.</speak>",
                    "narration.intro.voice": "VOICE12",
                    "narration.intro.tts_provider": "SONANTIC_LARGE",
                    "narration.intro.loudness": "-17.5",
                    "narration.intro.true_peak": "-2",
                    "narration.jump.ssml": "<speak>Something else, then.</speak>",
                    "narration.outro.voice": "VOICE12",
                }},
                { "uri": "spotify:delimiter" },
                { "uri": song('b') },
            ],
        });
        let plans = plans(&page);
        assert_eq!(plans.iter().map(|plan| plan.song.to_string()).collect::<Vec<_>>(), [song('a'), song('b')]);
        let intro = plans[0].intro.as_ref().unwrap();
        assert_eq!((&*intro.text, intro.voice, intro.maker), ("Evening. Rain on tin.", 12, 8));
        assert_eq!((intro.loudness, intro.peak), (-17.5, -2.0));
        let jump = plans[0].jump.as_ref().unwrap();
        assert_eq!((&*jump.text, jump.voice, jump.maker), ("Something else, then.", 1, 6));
        assert_eq!((jump.loudness, jump.peak), (-16.0, -3.0), "the usual ones");
        assert!(plans[0].outro.is_none(), "a voice without words says nothing");
        assert!(plans[1].intro.is_none() && plans[1].jump.is_none());
        assert!(next(&page).is_some_and(|next| path(next).is_some()));
        assert!(next(&json!({ "next_page_url": "" })).is_none() && super::plans(&json!([1])).is_empty());
    }

    #[test]
    fn knows_when_he_has_just_come() {
        let set = |letter: char| {
            let intro = json!({ "narration.intro.ssml": "<speak>Hi.</speak>" });
            [json!({ "uri": song(letter), "metadata": intro }), json!({ "uri": song('z') })]
        };
        let visit = |pages: Vec<Vec<Value>>| {
            let pages: Vec<Value> = pages.into_iter().map(|tracks| json!({ "tracks": tracks })).collect();
            json!({ "pages": pages })
        };
        let nothing = HashSet::new();
        let first = visit(vec![set('a').into()]);
        assert!(is_greeting(&first, &nothing));
        assert!(!is_greeting(&first, &HashSet::from([song('z').parse().unwrap()])), "Rustle has played it already");
        assert!(!is_greeting(&visit(vec![[set('a'), set('b')].concat()]), &nothing), "he is here for longer");
        assert!(!is_greeting(&visit(vec![set('a').into(), set('b').into()]), &nothing));
        assert!(!is_greeting(&visit(vec![]), &nothing) && !is_greeting(&json!({}), &nothing));
    }

    #[test]
    fn does_not_begin_with_what_is_hours_old() {
        let intro = json!({ "narration.intro.ssml": "<speak>Hi.</speak>" });
        let song = |letter: char, about: &Value| json!({ "uri": song(letter), "metadata": about });
        let nothing = json!({});
        let tracks = [song('a', &intro), song('b', &nothing), song('c', &intro), song('d', &nothing)];
        let page = json!({ "tracks": tracks, "next_page_url": "hm://more" });
        let latest = latest(page.clone());
        assert_eq!((&latest["tracks"], next(&latest)), (&json!(tracks[2..]), Some("hm://more")));
        let without = json!({ "tracks": [song('a', &nothing), song('b', &nothing)] });
        assert_eq!(super::latest(without.clone()), without, "nobody knows where it begins");
        assert_eq!(super::latest(json!(7)), json!(7));
        // Alone or not, it is the same page.
        assert_eq!(alone(json!({ "pages": [{ "tracks": [] }, page] })), page);
        assert_eq!((alone(page.clone()), alone(json!([1]))), (page, json!([1])));
    }

    #[test]
    fn shows_scripts_as_plain_words() {
        let script = "<speak version='1.0'><p>What a <emphasis>day</emphasis>!</p><p>Here is Bj<phoneme ph=\"x\">örk\
                      </phoneme> &amp; friends<break/>, with &#8220;R&amp;B&#x201D;</p>";
        assert_eq!(words(script), "What a day! Here is Björk & friends, with \u{201c}R&B\u{201d}");
        assert_eq!(words("Rock & roll; half <a note"), "Rock & roll; half");
        assert_eq!((words("<speak> <break/> </speak>"), words("")), (String::new(), String::new()));
    }

    #[test]
    fn asks_for_the_right_voice() {
        let talk = Talk { script: "<speak xml:lang=\"de-DE\">Hallo</speak>".into(), voice: 81, ..Talk::invented("") };
        let order = order(&talk).unwrap();
        let script = talk.script.as_bytes();
        assert_eq!(order[..2], [18, script.len() as u8]);
        assert_eq!(&order[2..2 + script.len()], script);
        // MP3, the language, the voice, who makes it, and 44,100 samples.
        let rest = [&[24, 5, 34, 5][..], b"de-DE", &[40, 81, 48, 6, 56, 196, 216, 2]].concat();
        assert_eq!(order[2 + script.len()..], rest);
        let english = super::order(&Talk::invented("<speak xml:lang='en-GB'>Hello</speak>")).unwrap();
        assert!(english.ends_with(&[b'>', 24, 5, 40, 1, 48, 6, 56, 196, 216, 2]), "no language");
        assert_eq!((voice("VOICE7"), voice("VOICE"), voice("X"), voice("VOICE-3")), (7, 1, 1, 1));
        assert_eq!((maker("POLLY"), maker("SONANTIC_FAST"), maker("NEW")), (3, 6, 6));
    }

    #[test]
    fn answers_only_lead_to_spotify() {
        assert!(path("hm://lexicon-session-provider/context-resolve/v2/session?contextUri=a:b").is_some());
        for wrong in ["hm://keymaster/token", "https://lexicon-session-provider/", "hm://lexicon-session-provider/../a"]
        {
            assert!(path(wrong).is_none(), "{wrong}");
        }
        assert!(is_spotifys("https://tts.spotifycdn.com/a.mp3?b=c"));
        for wrong in
            ["http://tts.spotifycdn.com/a", "https://example.com/.spotifycdn.com", "https://spotifycdn.com.a.b/"]
        {
            assert!(!is_spotifys(wrong), "{wrong}");
        }
    }

    /// Asks a server on this PC: the library has to hand over the address instead of going there.
    #[test]
    fn learns_where_the_recording_is() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/fulfill", server.local_addr().unwrap());
        let answers = std::thread::spawn(move || {
            let mut caller = server.accept().unwrap().0;
            let _ = caller.read(&mut [0; 4096]).unwrap();
            let answer =
                "HTTP/1.1 303 See Other\r\nLocation: https://tts.spotifycdn.com/a.mp3\r\nContent-Length: 0\r\n\r\n";
            caller.write_all(answer.as_bytes()).unwrap();
        });
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let answer = runtime.block_on(async {
            let request = http::Request::post(&address).body(Bytes::from_static(b"a")).unwrap();
            HttpClient::new(None).request_fut(request).unwrap().await.unwrap()
        });
        answers.join().unwrap();
        assert_eq!(answer.status(), StatusCode::SEE_OTHER);
        assert_eq!(answer.headers()[header::LOCATION], "https://tts.spotifycdn.com/a.mp3");
    }
}
