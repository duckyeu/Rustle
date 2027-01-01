//! The words to the song that is playing, also in other letters and other languages.

use std::sync::Arc;
use std::time::Instant;

use rustle_core::Uri;
use rustle_spotify::{Lyrics, Translation};

use super::{App, Msg, View, picture};
use crate::{demo, languages};

/// Spotify's own apps name a cover of about this size when they ask for lyrics.
const COVER: f32 = 640.0;

/// Lyrics in Latin letters. `None` for lines that need no other letters.
pub type Latin = Arc<[Option<String>]>;

/// The lyrics of a song, as far as they are here.
pub enum Words {
    Asked,
    Here(Lyrics),
    Missing,
    Failed(Arc<str>),
}

/// How far the translation of the words has come.
pub struct Translating {
    /// The language that was asked for along with the words of this song, and whether the
    /// answer is here.
    asked: Option<(Arc<str>, bool)>,
    /// The language that was shown last. It stays until another one is there to be shown,
    /// because its lines take a moment to close.
    pub language: Option<Arc<str>>,
}

impl Translating {
    pub(super) fn new(language: Option<Arc<str>>) -> Self {
        Self { asked: None, language }
    }

    /// Whether nobody has asked yet in which languages Spotify has this song.
    pub fn is_unknown(&self) -> bool {
        self.asked.is_none()
    }
}

/// What became of the wish to read the words in another language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Meaning<'a> {
    Off,
    Coming,
    Here(&'a Translation),
    /// The song is in that language already.
    Same,
    /// Spotify does not have it.
    Missing,
    Failed(&'a str),
}

impl App {
    /// Gets the lyrics of the current song while they are on screen, and their translation.
    pub(super) fn want_lyrics(&mut self) {
        if !self.settings.lyrics || *self.view() != View::Lyrics {
            return;
        }
        let Some(song) = self.queue.current().map(|track| track.uri) else { return };
        if self.words.as_ref().is_none_or(|(asked, _)| *asked != song) {
            (self.words, self.quote) = (Some((song, Words::Asked)), None);
            self.translating.asked = None;
            return self.ask_lyrics(self.settings.translate.clone());
        }
        let Some(language) = self.settings.translate.clone() else { return };
        let is_needed = match &self.words {
            Some((_, Words::Asked)) => true,
            Some((_, Words::Here(lyrics))) => !lyrics.is_in(&language) && lyrics.translation(&language).is_none(),
            _ => false,
        };
        if is_needed && self.translating.asked.as_ref().is_none_or(|(asked, _)| *asked != language) {
            self.ask_lyrics(Some(language));
        }
    }

    fn ask_lyrics(&mut self, language: Option<Arc<str>>) {
        let Some(track) = self.queue.current() else { return };
        let (song, cover) = (track.uri, picture(&track.album.images, COVER));
        self.translating.asked = language.clone().map(|language| (language, false));
        if self.is_demo {
            self.news(demo::lyrics(song, language));
        } else {
            self.ask(|library| library.lyrics(song, language, cover));
        }
    }

    /// Finds out in which languages Spotify has the words, for a listener who has the choice.
    pub(super) fn look_for_languages(&mut self) {
        if self.translating.asked.is_none() && matches!(self.words, Some((_, Words::Here(_)))) {
            self.ask_lyrics(Some("en".into()));
        }
    }

    /// Reads lyrics in another language from now on. `None` leaves them as they are.
    pub(super) fn translate(&mut self, language: Option<Arc<str>>) {
        // Choosing the same language once more is another try.
        let is_trouble = match &mut self.words {
            Some((_, Words::Here(lyrics))) => lyrics.trouble.take().is_some(),
            _ => false,
        };
        // Otherwise nobody has to ask again which languages there are.
        self.translating.asked.take_if(|(asked, _)| is_trouble || language.as_ref() == Some(asked));
        self.settings.translate = language;
        self.save_soon();
        // Of interest to somebody who has just chosen it. For the next songs it goes without
        // saying.
        if self.meaning() == Meaning::Same {
            self.say(self.about_translation());
        }
        self.show_translation();
    }

    /// Exchanges the language on screen as soon as there is another one to show, and says why
    /// there is none.
    fn show_translation(&mut self) {
        match self.meaning() {
            Meaning::Here(_) => self.translating.language.clone_from(&self.settings.translate),
            Meaning::Missing | Meaning::Failed(_) if *self.view() == View::Lyrics => {
                self.say(self.about_translation());
            }
            _ => {}
        }
    }

    /// What became of the translation, in one sentence.
    pub fn about_translation(&self) -> String {
        let language = languages::name(self.settings.translate.as_deref().unwrap_or_default());
        // A song in one kind of Chinese or Portuguese counts for both.
        let plain = language.split(" (").next().unwrap_or_default();
        match self.meaning() {
            Meaning::Off if language.is_empty() => "Shows below each line what it means".into(),
            Meaning::Off | Meaning::Here(_) => format!("Translated to {plain}. Press to change it."),
            Meaning::Coming => format!("The {language} translation is on its way"),
            Meaning::Same => format!("This song is in {plain} already"),
            Meaning::Missing => format!("Spotify has no {language} translation of this song"),
            Meaning::Failed(reason) => format!("The translation did not arrive. {reason}"),
        }
    }

    pub(super) fn take_lyrics(
        &mut self,
        song: Uri,
        language: Option<Arc<str>>,
        answer: Result<Option<Lyrics>, Arc<str>>,
    ) {
        // Another song may be playing by now.
        let Some((_, words)) = self.words.as_mut().filter(|(asked, _)| *asked == song) else { return };
        if let Some((asked, is_answered)) = &mut self.translating.asked
            && language.as_ref() == Some(asked)
        {
            *is_answered = true;
        }
        if let Words::Here(shown) = words {
            // They are on screen already, and only their translation is new.
            match answer {
                Ok(Some(more)) => shown.add(more),
                Ok(None) => {}
                Err(reason) => shown.trouble = Some(reason),
            }
            return self.show_translation();
        }
        *words = match answer {
            Ok(Some(lyrics)) => {
                let lines = lyrics.lines.iter().map(|line| line.text.clone()).collect();
                *words = Words::Here(lyrics);
                self.words_at = Instant::now();
                self.show_translation();
                return self.rewrite(song, lines);
            }
            Ok(None) => Words::Missing,
            Err(reason) => Words::Failed(reason),
        };
        self.words_at = Instant::now();
    }

    /// Asks Windows for the lyrics in Latin letters, on a thread of its own.
    fn rewrite(&mut self, song: Uri, lines: Vec<Arc<str>>) {
        self.latin = None;
        let post = self.post.clone();
        std::thread::spawn(move || {
            let lines: Vec<&str> = lines.iter().map(|line| &**line).collect();
            let latin = rustle_win::latin(&lines);
            if latin.iter().any(Option::is_some) {
                post.send(Msg::Latin(song, latin.into()));
            }
        });
    }

    pub fn meaning(&self) -> Meaning<'_> {
        let (Some(language), Some((_, Words::Here(lyrics)))) = (&self.settings.translate, &self.words) else {
            return Meaning::Off;
        };
        if lyrics.is_in(language) {
            return Meaning::Same;
        }
        if let Some(translation) = lyrics.translation(language) {
            return Meaning::Here(translation);
        }
        let is_answered = |(asked, is_answered): &(Arc<str>, bool)| asked == language && *is_answered;
        match &lyrics.trouble {
            _ if !self.translating.asked.as_ref().is_some_and(is_answered) => Meaning::Coming,
            Some(reason) => Meaning::Failed(reason),
            None => Meaning::Missing,
        }
    }

    /// The connection is back.
    pub(super) fn retry_lyrics(&mut self) {
        self.words.take_if(|(_, words)| matches!(words, Words::Failed(_)));
        if matches!(self.meaning(), Meaning::Failed(_)) {
            self.translating.asked = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;
    use rustle_spotify::{LyricLine, News};

    fn lyrics(translations: &[&str]) -> Lyrics {
        let translation = |language: &&str| Translation {
            language: (*language).into(),
            lines: vec![format!("A line in {language}").into()],
        };
        Lyrics {
            lines: vec![LyricLine { at: 0, text: "Eine Zeile".into() }],
            synced: true,
            language: "de".into(),
            translations: translations.iter().map(translation).collect(),
            ..Lyrics::default()
        }
    }

    #[test]
    fn a_translation_joins_the_words_that_are_there() {
        let mut app =
            App::new(&egui::Context::default(), std::env::temp_dir().join("rustle-tests-without-files"), true);
        let song = crate::demo::track(1).uri;
        app.words = Some((song, Words::Asked));
        app.news(News::Lyrics(song, None, Ok(Some(lyrics(&[])))));
        assert_eq!(app.meaning(), Meaning::Off);
        // A romanization of the song before comes too late.
        app.post.send(Msg::Latin(song, vec![Some("this one".into())].into()));
        app.post.send(Msg::Latin(crate::demo::track(2).uri, vec![Some("another".into())].into()));
        app.receive();
        assert!(app.latin.as_ref().is_some_and(|(shown, _)| *shown == song));
        app.translate(Some("en".into()));
        assert_eq!(app.meaning(), Meaning::Coming);
        // An answer to an earlier question does not end the waiting.
        app.translating.asked = Some(("en".into(), false));
        app.news(News::Lyrics(song, Some("fr".into()), Ok(Some(lyrics(&["fr"])))));
        assert_eq!(app.meaning(), Meaning::Coming);
        app.news(News::Lyrics(song, Some("en".into()), Err("No connection.".into())));
        assert_eq!(app.meaning(), Meaning::Failed("No connection."));
        app.news(News::Lyrics(song, Some("en".into()), Ok(Some(lyrics(&[])))));
        assert_eq!(app.meaning(), Meaning::Missing);
        app.news(News::Lyrics(song, Some("en".into()), Ok(Some(lyrics(&["en-US"])))));
        assert!(matches!(app.meaning(), Meaning::Here(translation) if &*translation.lines[0] == "A line in en-US"));
        assert_eq!(app.translating.language.as_deref(), Some("en"));
        // The language on screen stays until the next one is here, so that its lines can close.
        app.translate(Some("fr".into()));
        assert_eq!(app.translating.language.as_deref(), Some("fr"), "that one has come already");
        app.translate(Some("sv".into()));
        assert_eq!((app.meaning(), app.translating.language.as_deref()), (Meaning::Coming, Some("fr")));
        app.translate(Some("de".into()));
        assert_eq!(app.meaning(), Meaning::Same);
        assert_eq!(&*app.said.as_ref().unwrap().0, "This song is in German already");
        // The words of another song come too late.
        app.news(News::Lyrics(crate::demo::track(2).uri, None, Ok(None)));
        assert!(matches!(&app.words, Some((_, Words::Here(lyrics))) if lyrics.translations.len() == 2));
    }
}
