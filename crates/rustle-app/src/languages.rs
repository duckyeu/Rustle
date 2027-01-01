//! The languages that lyrics can be translated to.

/// The code of a language, its name in English, and the one that its speakers use.
///
/// Those that are written from right to left, or whose letters change with their neighbours,
/// are not here: Rustle could not draw them correctly.
pub struct Language {
    pub code: &'static str,
    pub name: &'static str,
    pub own: &'static str,
}

const LANGUAGES: [(&str, &str, &str); 36] = [
    ("en", "English", "English"),
    ("bg", "Bulgarian", "Български"),
    ("ca", "Catalan", "Català"),
    ("zh-CN", "Chinese (simplified)", "简体中文"),
    ("zh-TW", "Chinese (traditional)", "繁體中文"),
    ("hr", "Croatian", "Hrvatski"),
    ("cs", "Czech", "Čeština"),
    ("da", "Danish", "Dansk"),
    ("nl", "Dutch", "Nederlands"),
    ("et", "Estonian", "Eesti"),
    ("fil", "Filipino", "Filipino"),
    ("fi", "Finnish", "Suomi"),
    ("fr", "French", "Français"),
    ("de", "German", "Deutsch"),
    ("el", "Greek", "Ελληνικά"),
    ("hu", "Hungarian", "Magyar"),
    ("id", "Indonesian", "Bahasa Indonesia"),
    ("it", "Italian", "Italiano"),
    ("ja", "Japanese", "日本語"),
    ("ko", "Korean", "한국어"),
    ("lv", "Latvian", "Latviešu"),
    ("lt", "Lithuanian", "Lietuvių"),
    ("ms", "Malay", "Bahasa Melayu"),
    ("no", "Norwegian", "Norsk"),
    ("pl", "Polish", "Polski"),
    ("pt-BR", "Portuguese (Brazil)", "Português"),
    ("pt-PT", "Portuguese (Portugal)", "Português"),
    ("ro", "Romanian", "Română"),
    ("ru", "Russian", "Русский"),
    ("sr", "Serbian", "Српски"),
    ("sk", "Slovak", "Slovenčina"),
    ("sl", "Slovenian", "Slovenščina"),
    ("es", "Spanish", "Español"),
    ("sv", "Swedish", "Svenska"),
    ("uk", "Ukrainian", "Українська"),
    ("vi", "Vietnamese", "Tiếng Việt"),
];

/// All of them: English first, then the language of the region that Windows is set to, and
/// the others by name.
pub fn choices(region: &str) -> impl Iterator<Item = Language> {
    let near = find(region).filter(|index| *index > 0);
    let rest = (1..LANGUAGES.len()).filter(move |index| near != Some(*index));
    std::iter::once(0).chain(near).chain(rest).map(|index| {
        let (code, name, own) = LANGUAGES[index];
        Language { code, name, own }
    })
}

/// What a language is called in English.
pub fn name(code: &str) -> &str {
    find(code).map_or(code, |index| LANGUAGES[index].1)
}

fn find(code: &str) -> Option<usize> {
    let is_exact = |(known, ..): &(&str, &str, &str)| known.eq_ignore_ascii_case(code);
    let is_near = |(known, ..): &(&str, &str, &str)| rustle_spotify::is_same_language(known, code);
    LANGUAGES.iter().position(is_exact).or_else(|| LANGUAGES.iter().position(is_near))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_languages_come_first() {
        let first = |region| choices(region).take(3).map(|language| language.name).collect::<Vec<_>>();
        assert_eq!(first("en-US"), ["English", "Bulgarian", "Catalan"]);
        assert_eq!(first("de-AT"), ["English", "German", "Bulgarian"]);
        assert_eq!(first("nb-NO"), ["English", "Norwegian", "Bulgarian"]);
        assert_eq!(first("pt-PT"), ["English", "Portuguese (Portugal)", "Bulgarian"]);
        assert_eq!(first(""), first("ar-EG"));
        for region in ["", "en-GB", "de-DE", "zh-HK"] {
            let mut codes: Vec<_> = choices(region).map(|language| language.code).collect();
            codes.sort_unstable();
            codes.dedup();
            assert_eq!(codes.len(), LANGUAGES.len(), "each one is there once: {region}");
        }
    }

    #[test]
    fn languages_have_names() {
        assert_eq!(
            [name("de-CH"), name("zh-TW"), name("tl"), name("xx")],
            ["German", "Chinese (traditional)", "Filipino", "xx"]
        );
    }
}
