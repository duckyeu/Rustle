//! Writes words from other alphabets with Latin letters, so that they can be sung along.
//!
//! Windows does most of this itself. Nothing leaves this computer.

use std::ptr::{null, null_mut};

use windows::Win32::Globalization::{
    UErrorCode, UTRANS_FORWARD, utrans_close, utrans_openU, utrans_transUChars,
};
use windows::core::HSTRING;

/// Alphabets that can be written in a way that helps. Arabic and Hebrew are left out,
/// because they do not write their vowels: nobody could sing what would come out.
fn is_foreign(letter: char) -> bool {
    matches!(u32::from(letter), 0x370..=0x58F | 0x900..=0xE7F | 0x10A0..=0x11FF) || is_asian(letter)
}

fn is_asian(letter: char) -> bool {
    is_kana(letter) || is_han(letter) || matches!(u32::from(letter), 0xAC00..=0xD7A3)
}

fn is_kana(letter: char) -> bool {
    matches!(u32::from(letter), 0x3041..=0x30FF)
}

fn is_han(letter: char) -> bool {
    matches!(u32::from(letter), 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0x3005)
}

/// One answer for each line: `None` if there is nothing to rewrite, or no good way to do it.
/// All lines of a song belong together, because one line alone may not tell the language.
/// Takes a moment, so not for the thread that draws.
pub fn latin(lines: &[&str]) -> Vec<Option<String>> {
    let all = || lines.iter().flat_map(|line| line.chars());
    if !all().any(is_foreign) {
        return vec![None; lines.len()];
    }
    let japanese = all().any(is_kana);
    let cyrillic = Cyrillic::of(all());
    let rules = Rules::open(if all().any(is_han) && !japanese {
        // The marks tell the tones of Chinese.
        "Any-Latin"
    } else {
        "Any-Latin; NFD; [:Nonspacing Mark:] Remove; NFC"
    });
    let rewrite = |line: &&str| {
        if !line.chars().any(is_foreign) {
            return None;
        }
        let line = cyrillic
            .as_ref()
            .map_or_else(|| (*line).to_owned(), |table| table.rewrite(line));
        let line = if japanese {
            readings(&line).or_else(|| (!line.chars().any(is_han)).then_some(line))?
        } else {
            line
        };
        let line = if line.chars().any(is_foreign) {
            rules.as_ref()?.rewrite(&line)?
        } else {
            line
        };
        Some(line.split_whitespace().collect::<Vec<_>>().join(" "))
    };
    lines.iter().map(rewrite).collect()
}

/// How a Japanese line is read, with spaces between the words. `None` if Windows cannot tell:
/// its signs are read differently in Chinese, and a wrong reading is worse than none.
fn readings(line: &str) -> Option<String> {
    use windows::Globalization::JapanesePhoneticAnalyzer;
    /// Windows takes no more than this at once.
    const MOST: usize = 100;
    let mut read = String::new();
    for part in line.split_whitespace() {
        if !part.chars().any(is_asian) {
            read.push_str(part);
            read.push(' ');
            continue;
        }
        if part.encode_utf16().count() > MOST {
            return None;
        }
        let words = JapanesePhoneticAnalyzer::GetWords(&HSTRING::from(part)).ok()?;
        if words.Size().ok()? == 0 {
            return None;
        }
        for word in words {
            let shown = word.DisplayText().ok()?.to_string_lossy();
            // Three small words sound different from how they are written.
            let sound = match shown.as_str() {
                "は" => "わ".to_owned(),
                "へ" => "え".to_owned(),
                "を" => "お".to_owned(),
                _ => word.YomiText().ok()?.to_string_lossy(),
            };
            if sound.chars().any(is_han) {
                return None;
            }
            if sound.chars().any(char::is_alphanumeric) && !read.is_empty() {
                read.push(' ');
            }
            read.push_str(&sound);
        }
        read.push(' ');
    }
    Some(read)
}

/// The usual way to write Russian and Ukrainian for English readers. The rules in Windows
/// are made for libraries, with marks that nobody can sing.
struct Cyrillic {
    ukrainian: bool,
}

impl Cyrillic {
    /// `None` for other languages, which use letters that are not in the table.
    fn of(letters: impl Iterator<Item = char>) -> Option<Self> {
        let mut found = None;
        for letter in letters
            .flat_map(char::to_lowercase)
            .filter(|&letter| ('\u{400}'..='\u{52f}').contains(&letter))
        {
            let table = found.get_or_insert(Self { ukrainian: false });
            table.ukrainian |= matches!(letter, 'і' | 'ї' | 'є' | 'ґ');
            table.letter(letter, false, None)?;
        }
        found
    }

    /// `opens`: at the start of a word, or after a vowel or a sign that keeps sounds apart.
    fn letter(&self, letter: char, opens: bool, before: Option<char>) -> Option<&'static str> {
        Some(match letter {
            'а' => "a",
            'б' => "b",
            'в' => "v",
            'г' if self.ukrainian => "h",
            'г' | 'ґ' => "g",
            'д' => "d",
            'е' if opens && !self.ukrainian => "ye",
            'е' | 'э' => "e",
            'ё' if matches!(before, Some('ж' | 'ч' | 'ш' | 'щ')) => "o",
            'ё' => "yo",
            'є' => "ye",
            'ж' => "zh",
            'з' => "z",
            'и' if self.ukrainian => "y",
            'и' | 'і' => "i",
            'ї' => "yi",
            // "Krasivyy" would only add a letter.
            'й' if before == Some('ы') || self.ukrainian && before == Some('и') => "",
            'й' | 'ы' => "y",
            'к' => "k",
            'л' => "l",
            'м' => "m",
            'н' => "n",
            'о' => "o",
            'п' => "p",
            'р' => "r",
            'с' => "s",
            'т' => "t",
            'у' => "u",
            'ў' => "w",
            'ф' => "f",
            'х' => "kh",
            'ц' => "ts",
            'ч' => "ch",
            'ш' => "sh",
            'щ' => "shch",
            'ъ' | 'ь' => "",
            'ю' => "yu",
            'я' => "ya",
            _ => return None,
        })
    }

    fn rewrite(&self, line: &str) -> String {
        let letters: Vec<char> = line.chars().collect();
        let small = |at: usize| {
            letters
                .get(at)
                .and_then(|letter| letter.to_lowercase().next())
        };
        let mut written = String::with_capacity(line.len());
        for (i, &letter) in letters.iter().enumerate() {
            let before = i.checked_sub(1).and_then(small);
            let opens = before
                .is_none_or(|before| !before.is_alphabetic() || "аеёиоуыэюяъьіїє".contains(before));
            let Some(new) = small(i).and_then(|small| self.letter(small, opens, before)) else {
                written.push(letter);
                continue;
            };
            let is_big = |at: usize| letters.get(at).is_some_and(|letter| letter.is_uppercase());
            if !letter.is_uppercase() {
                written.push_str(new);
            } else if is_big(i + 1) || i > 0 && is_big(i - 1) {
                written.push_str(&new.to_uppercase());
            } else {
                let mut rest = new.chars();
                written.extend(rest.next().map(|first| first.to_ascii_uppercase()));
                written.push_str(rest.as_str());
            }
        }
        written
    }
}

/// Rules for rewriting text that come with Windows.
struct Rules(*mut *mut core::ffi::c_void);

impl Rules {
    fn open(name: &str) -> Option<Self> {
        let name: Vec<u16> = name.encode_utf16().collect();
        let length = i32::try_from(name.len()).ok()?;
        let mut status = UErrorCode(0);
        // SAFETY: `name` is as long as stated and outlives the call. No rules of our own are
        // given, and Windows does not have to explain mistakes in them.
        let rules = unsafe {
            utrans_openU(
                name.as_ptr(),
                length,
                UTRANS_FORWARD,
                null(),
                0,
                null_mut(),
                &raw mut status,
            )
        };
        // Numbers below zero are only remarks.
        (status.0 <= 0 && !rules.is_null()).then_some(Self(rules))
    }

    fn rewrite(&self, text: &str) -> Option<String> {
        let mut text: Vec<u16> = text.encode_utf16().collect();
        let mut length = i32::try_from(text.len()).ok()?;
        let mut end = length;
        // One sign can become a whole syllable.
        text.resize(text.len() * 8 + 64, 0);
        let room = i32::try_from(text.len()).ok()?;
        let mut status = UErrorCode(0);
        // SAFETY: the rules are open until `self` is dropped. `text` has `room` units, of which
        // the first `length` are the text, and everything outlives the call.
        unsafe {
            utrans_transUChars(
                self.0.cast_const().cast(),
                text.as_mut_ptr(),
                &raw mut length,
                room,
                0,
                &raw mut end,
                &raw mut status,
            );
        }
        let written = text.get(..usize::try_from(length).ok()?)?;
        (status.0 <= 0).then(|| String::from_utf16_lossy(written))
    }
}

impl Drop for Rules {
    fn drop(&mut self) {
        // SAFETY: opened in `open`, and closed only here.
        unsafe { utrans_close(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(line: &str) -> String {
        latin(&[line])[0].clone().unwrap_or_default()
    }

    #[test]
    fn writes_russian_and_ukrainian_as_they_sound() {
        assert_eq!(
            one("Ещё один зелёный подъезд"),
            "Yeshcho odin zelyony podyezd"
        );
        assert_eq!(one("Моя ночь, ЖУК и Юля"), "Moya noch, ZHUK i Yulya");
        assert_eq!(one("Гарний їжак і ґанок"), "Harny yizhak i ganok");
    }

    #[test]
    fn writes_other_alphabets() {
        assert_eq!(one("안녕하세요"), "annyeonghaseyo");
        assert_eq!(one("你好"), "nǐ hǎo");
        assert_eq!(one("καλημέρα"), "kalemera");
    }

    #[test]
    fn leaves_the_rest_alone() {
        assert_eq!(
            latin(&["An invented line", "", "Größe"]),
            [None, None, None]
        );
        assert_eq!(latin(&["שלום"]), [None]);
        assert_eq!(latin(&["Oh yeah", "Да"]), [None, Some("Da".into())]);
    }

    #[test]
    fn never_reads_japanese_as_chinese() {
        // Reading the signs needs parts of Windows that may be missing. Then there is no answer.
        let lines = latin(&["さくら", "今日は雨"]);
        assert_eq!(lines[0].as_deref(), Some("sakura"));
        assert!(
            lines[1]
                .as_ref()
                .is_none_or(|line| line.contains("wa") && line.contains("ame"))
        );
    }
}
