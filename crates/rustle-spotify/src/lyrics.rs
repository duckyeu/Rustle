//! The words to a song, from Spotify's own service.

use librespot_core::error::ErrorKind;
use librespot_core::{Session, SpotifyId};
use rustle_core::Uri;
use serde_json::Value;

use crate::reader::{Answer, PATIENCE, explain, unreadable};
use crate::{LyricLine, Lyrics};

/// `None` if Spotify has no lyrics for the song.
pub async fn read(session: &Session, song: Uri) -> Answer<Option<Lyrics>> {
    let id = SpotifyId::from_base62(song.id()).map_err(unreadable)?;
    match tokio::time::timeout(PATIENCE, session.spclient().get_lyrics(&id)).await {
        Ok(Ok(bytes)) => Ok(convert(&serde_json::from_slice(&bytes).map_err(unreadable)?)),
        Ok(Err(error)) if error.kind == ErrorKind::NotFound => Ok(None),
        Ok(Err(error)) => Err(explain(&error)),
        Err(_) => Err("Spotify did not answer in time.".into()),
    }
}

fn convert(answer: &Value) -> Option<Lyrics> {
    let lyrics = &answer["lyrics"];
    let synced = lyrics["syncType"].as_str() == Some("LINE_SYNCED");
    let number = |value: &Value| value.as_u64().or_else(|| value.as_str()?.parse().ok());
    let line = |line: &Value| {
        let text = line["words"].as_str()?.trim();
        let at = number(&line["startTimeMs"]).and_then(|at| u32::try_from(at).ok()).unwrap_or(0);
        // Without words, the music plays on alone.
        Some(LyricLine { at, text: if text == "\u{266a}" { "" } else { text }.into() })
    };
    let mut lines: Vec<LyricLine> = lyrics["lines"].as_array()?.iter().filter_map(line).collect();
    if lines.iter().all(|line| line.text.is_empty()) {
        return None;
    }
    // Lines out of order would make the page jump back and forth.
    let synced = synced && lines.is_sorted_by_key(|line| line.at);
    if synced && lines[0].at > 4000 && !lines[0].text.is_empty() {
        lines.insert(0, LyricLine { at: 0, text: "".into() });
    }
    while lines.last().is_some_and(|line| line.text.is_empty()) {
        lines.pop();
    }
    let by = lyrics["providerDisplayName"].as_str().or_else(|| lyrics["provider"].as_str()).unwrap_or_default();
    Some(Lyrics { lines, synced, by: by.into() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_lines_and_when_they_are_sung() {
        let answer = |kind: &str| {
            json!({ "lyrics": { "syncType": kind, "providerDisplayName": "Somebody", "lines": [
                { "startTimeMs": "9000", "words": "An invented line" },
                { "startTimeMs": "12000", "words": "\u{266a}" },
                { "startTimeMs": "20000", "words": " Another one " },
                { "startTimeMs": "25000", "words": "" },
            ]}})
        };
        let lyrics = convert(&answer("LINE_SYNCED")).unwrap();
        let lines: Vec<_> = lyrics.lines.iter().map(|line| (line.at, &*line.text)).collect();
        assert_eq!(lines, [(0, ""), (9000, "An invented line"), (12000, ""), (20000, "Another one")]);
        assert!(lyrics.synced && &*lyrics.by == "Somebody");
        assert!(!convert(&answer("UNSYNCED")).unwrap().synced);
        assert!(convert(&json!({})).is_none());
        assert!(convert(&json!({ "lyrics": { "lines": [{ "words": "" }] } })).is_none());
    }
}
