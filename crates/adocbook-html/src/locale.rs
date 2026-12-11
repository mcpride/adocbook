//! The texts of the user interface in other languages (adocBook).
//!
//! The templates, the scripts and the code contain the English texts. A
//! language needs a file in `front-end/locales` that translates them.

use std::collections::BTreeMap;
use std::sync::LazyLock;

type Texts = BTreeMap<String, String>;

static ENGLISH: Texts = Texts::new();
static GERMAN: LazyLock<Texts> =
    LazyLock::new(|| load(include_str!("../front-end/locales/de.json")));

fn load(json: &str) -> Texts {
    serde_json::from_str(json).expect("valid locale")
}

/// The language of the user interface.
#[derive(Clone, Copy)]
pub(crate) struct Locale {
    /// The translated texts, by the English ones.
    pub(crate) texts: &'static Texts,
}

impl Locale {
    /// Returns the locale for a language like `de` or `de-AT`.
    pub(crate) fn new(language: &str) -> Locale {
        let primary = language.split(['-', '_']).next().unwrap_or_default();
        let texts = match primary.to_ascii_lowercase().as_str() {
            "de" => &*GERMAN,
            _ => &ENGLISH,
        };
        Locale { texts }
    }

    /// Translates a text. Returns the English one if there's no translation.
    pub(crate) fn text<'a>(&self, english: &'a str) -> &'a str {
        self.texts.get(english).map_or(english, String::as_str)
    }
}

impl Default for Locale {
    fn default() -> Locale {
        Locale { texts: &ENGLISH }
    }
}

#[test]
fn locales_match_the_texts() {
    use crate::html::{CAPTIONS, FOOTNOTE_TITLE};
    use crate::html_handlebars::{NOT_FOUND_CONTENT, NOT_FOUND_TITLE};
    use regex::Regex;
    use std::collections::BTreeSet;

    let mut expected =
        BTreeSet::from([NOT_FOUND_CONTENT, NOT_FOUND_TITLE, FOOTNOTE_TITLE].map(str::to_owned));
    expected.extend(CAPTIONS.iter().map(|(_, caption)| (*caption).to_owned()));
    for (regex, sources) in [
        (
            r#"\{\{t "([^"]+)"\}\}"#,
            &[include_str!("../front-end/templates/index.hbs")][..],
        ),
        (
            r"uiText\(\s*'((?:[^'\\]|\\.)+)'\s*\)",
            &[
                include_str!("../front-end/js/book.js"),
                include_str!("../front-end/searcher/searcher.js"),
            ][..],
        ),
    ] {
        let regex = Regex::new(regex).unwrap();
        for source in sources {
            let count = expected.len();
            expected.extend(
                regex
                    .captures_iter(source)
                    .map(|captures| captures[1].replace(r"\'", "'")),
            );
            assert!(expected.len() > count, "no texts found with {regex}");
        }
    }

    let actual: BTreeSet<_> = Locale::new("de").texts.keys().cloned().collect();
    assert_eq!(actual, expected);
}

#[test]
fn languages() {
    assert_eq!(Locale::new("de").text("Light"), "Hell");
    assert_eq!(Locale::new("de-AT").text("Light"), "Hell");
    assert_eq!(Locale::new("de").text("Unknown"), "Unknown");
    assert_eq!(Locale::new("fr").text("Light"), "Light");
}
