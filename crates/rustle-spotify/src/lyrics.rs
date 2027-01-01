//! The words to a song, from Spotify's own service, and what they mean in other languages.

use http::Method;
use librespot_core::error::ErrorKind;
use librespot_core::{Error, Session, SpotifyId};
use rustle_core::Uri;
use serde_json::Value;
use tokio::time::timeout;

use crate::reader::{Answer, PATIENCE, encoded, explain, unreadable};
use crate::{LyricLine, Lyrics, Translation};

/// Stands for every language there is.
const ALL: &str = "all";

/// `None` if Spotify has no lyrics for the song. A translation that does not come is no
/// reason to keep the lyrics back: `early` gets them if it takes another question.
pub async fn read(
    session: &Session,
    song: Uri,
    language: Option<&str>,
    cover: Option<&str>,
    early: impl FnOnce(Lyrics),
) -> Answer<Option<Lyrics>> {
    let id = SpotifyId::from_base62(song.id()).map_err(unreadable)?.to_base62();
    let ask =
        async |address: String| answer(session.spclient().request_as_json(&Method::GET, &address, None, None)).await;
    let Some(language) = language else { return ask(address(&id, None, None)).await };
    let mut lyrics = match ask(address(&id, cover, Some(ALL))).await {
        Ok(Some(lyrics)) => lyrics,
        other => {
            let lyrics = ask(address(&id, None, None)).await?;
            return Ok(lyrics.map(|lyrics| Lyrics { trouble: other.err(), ..lyrics }));
        }
    };
    // Spotify's own apps ask for all languages or for one, depending on who asks.
    if !lyrics.is_in(language) && lyrics.translation(language).is_none() {
        early(lyrics.clone());
        match ask(address(&id, cover, Some(language))).await {
            Ok(more) => more.into_iter().for_each(|more| lyrics.add(more)),
            Err(reason) => lyrics.trouble = Some(reason),
        }
    }
    Ok(Some(lyrics))
}

/// Without a language, only the lyrics themselves come.
fn address(id: &str, cover: Option<&str>, language: Option<&str>) -> String {
    let mut address = format!("/color-lyrics/v2/track/{id}");
    if let Some(cover) = cover {
        address.push_str(&format!("/image/{}", encoded(cover)));
    }
    if let Some(language) = language {
        address.push_str(&format!("?format=json&vocalRemoval=false&clientLanguage={}", encoded(language)));
    }
    address
}

async fn answer(work: impl Future<Output = Result<bytes::Bytes, Error>>) -> Answer<Option<Lyrics>> {
    match timeout(PATIENCE, work).await {
        Ok(Ok(bytes)) => Ok(convert(&serde_json::from_slice(&bytes).map_err(unreadable)?)),
        Ok(Err(error)) if error.kind == ErrorKind::NotFound => Ok(None),
        Ok(Err(error)) => Err(explain(&error)),
        Err(_) => Err("Spotify did not answer in time.".into()),
    }
}

fn convert(answer: &Value) -> Option<Lyrics> {
    let lyrics = &answer["lyrics"];
    let synced = lyrics["syncType"].as_str().is_some_and(|kind| kind.ends_with("_SYNCED"));
    let number = |value: &Value| value.as_u64().or_else(|| value.as_str()?.parse().ok());
    let all = lyrics["lines"].as_array()?;
    // Each line with its place in the answer, which leads to its translations.
    let mut lines: Vec<(Option<usize>, LyricLine)> = Vec::with_capacity(all.len() + 1);
    for (place, line) in all.iter().enumerate() {
        let Some(text) = line["words"].as_str() else { continue };
        let at = number(&line["startTimeMs"]).and_then(|at| u32::try_from(at).ok()).unwrap_or(0);
        lines.push((Some(place), LyricLine { at, text: words(text).into() }));
    }
    if lines.iter().all(|(_, line)| line.text.is_empty()) {
        return None;
    }
    // Lines out of order would make the page jump back and forth.
    let synced = synced && lines.is_sorted_by_key(|(_, line)| line.at);
    if synced && lines[0].1.at > 4000 && !lines[0].1.text.is_empty() {
        lines.insert(0, (None, LyricLine { at: 0, text: "".into() }));
    }
    while lines.last().is_some_and(|(_, line)| line.text.is_empty()) {
        lines.pop();
    }
    let mut translations: Vec<Translation> = Vec::new();
    for other in lyrics["alternatives"].as_array().into_iter().flatten() {
        let (Some(language), Some(texts)) = (other["language"].as_str(), other["lines"].as_array()) else { continue };
        // One line more or less, and all the others would be beside the wrong ones.
        let is_known = translations.iter().any(|known| known.language.eq_ignore_ascii_case(language));
        if language.is_empty() || texts.len() != all.len() || is_known {
            continue;
        }
        let translated = |(place, line): &(Option<usize>, LyricLine)| {
            let text = place.and_then(|place| texts[place].as_str()).map(words).unwrap_or_default();
            // Nobody has to read the same thing twice, nor words where nobody sings.
            let is_needed = !line.text.is_empty() && text.to_lowercase() != line.text.to_lowercase();
            if is_needed { text.into() } else { "".into() }
        };
        translations.push(Translation { language: language.into(), lines: lines.iter().map(translated).collect() });
    }
    let by = lyrics["providerDisplayName"].as_str().or_else(|| lyrics["provider"].as_str()).unwrap_or_default();
    Some(Lyrics {
        lines: lines.into_iter().map(|(_, line)| line).collect(),
        synced,
        by: by.into(),
        language: lyrics["language"].as_str().unwrap_or_default().into(),
        translations,
        trouble: None,
    })
}

/// Without words, the music plays on alone.
fn words(text: &str) -> &str {
    let text = text.trim();
    if text == "\u{266a}" { "" } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn song(kind: &str) -> Value {
        json!({ "lyrics": { "syncType": kind, "providerDisplayName": "Somebody", "lines": [
            { "startTimeMs": "9000", "words": "An invented line" },
            { "startTimeMs": "12000", "words": "\u{266a}" },
            { "startTimeMs": "20000", "words": " Another one " },
            { "startTimeMs": "25000", "words": "" },
        ]}})
    }

    #[test]
    fn reads_lines_and_when_they_are_sung() {
        let lyrics = convert(&song("LINE_SYNCED")).unwrap();
        let lines: Vec<_> = lyrics.lines.iter().map(|line| (line.at, &*line.text)).collect();
        assert_eq!(lines, [(0, ""), (9000, "An invented line"), (12000, ""), (20000, "Another one")]);
        assert!(lyrics.synced && &*lyrics.by == "Somebody" && lyrics.translations.is_empty());
        assert!(convert(&song("SYLLABLE_SYNCED")).unwrap().synced, "that is even more exact");
        assert!(!convert(&song("UNSYNCED")).unwrap().synced);
        assert!(convert(&json!({})).is_none());
        assert!(convert(&json!({ "lyrics": { "lines": [{ "words": "" }] } })).is_none());
    }

    #[test]
    fn every_translated_line_stands_beside_its_own() {
        let mut answer = song("LINE_SYNCED");
        answer["lyrics"]["language"] = json!("en");
        answer["lyrics"]["alternatives"] = json!([
            { "language": "de", "lines": ["Eine erfundene Zeile", "\u{266a}", " Noch eine ", ""] },
            { "language": "DE", "lines": ["a", "b", "c", "d"] },
            { "language": "en", "lines": ["AN INVENTED LINE", "", "another one", ""] },
            { "language": "fr", "lines": ["Une ligne de moins", "", "Encore"] },
            { "language": "es", "lines": ["Una frase inventada", null, 5, ""] },
            { "language": "", "lines": ["?", "?", "?", "?"] },
            { "language": "it" },
        ]);
        let lyrics = convert(&answer).unwrap();
        let known: Vec<&str> = lyrics.translations.iter().map(|one| &*one.language).collect();
        assert_eq!(known, ["de", "en", "es"], "what cannot be put beside the lines is left out");
        let lines = |language: &str| {
            let translation = lyrics.translation(language).unwrap();
            translation.lines.iter().map(|line| &**line).collect::<Vec<_>>()
        };
        // The first line is Rustle's own: the music before the words.
        assert_eq!(lines("de"), ["", "Eine erfundene Zeile", "", "Noch eine"]);
        assert_eq!(lines("en"), [""; 4], "that is what is sung");
        assert_eq!(lines("es"), ["", "Una frase inventada", "", ""]);
        assert!(lyrics.is_in("en-US") && !lyrics.is_in("de"));
        assert!(lyrics.translations.iter().all(|one| one.lines.len() == lyrics.lines.len()));
    }

    #[test]
    fn asks_like_spotifys_own_apps() {
        assert_eq!(address("a1", None, None), "/color-lyrics/v2/track/a1");
        assert_eq!(address("a1", Some("https://i.scdn.co/image/ab"), Some(ALL)), {
            "/color-lyrics/v2/track/a1/image/https%3A%2F%2Fi.scdn.co%2Fimage%2Fab\
             ?format=json&vocalRemoval=false&clientLanguage=all"
        });
        assert_eq!(address("a1", None, Some("pt-BR")), {
            "/color-lyrics/v2/track/a1?format=json&vocalRemoval=false&clientLanguage=pt-BR"
        });
    }
}
