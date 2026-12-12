//! The sitemap, which lists the pages in all languages for search engines.
//!
//! See <https://www.sitemaps.org/protocol.html>, and for the links between
//! translations
//! <https://developers.google.com/search/docs/specialty/international/localized-versions#sitemap>.

use adocbook_html::Page;
use anyhow::{Error, bail};
use mdbook_core::utils::escape_html_attribute;
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use serde::Deserialize;
use std::collections::HashMap;

/// The characters that can't be in the path of a URL.
const NOT_IN_PATH: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

/// The address that a book is published at. It ends with a slash.
#[derive(Debug, Clone, Deserialize)]
#[serde(try_from = "String")]
pub struct BaseUrl(String);

impl TryFrom<String> for BaseUrl {
    type Error = Error;

    fn try_from(mut url: String) -> Result<Self, Error> {
        let rest = (url.strip_prefix("https://")).or_else(|| url.strip_prefix("http://"));
        let is_valid = rest.is_some_and(|rest| {
            !rest.starts_with('/')
                && !rest.is_empty()
                && !rest.contains(|c: char| c.is_whitespace() || matches!(c, '?' | '#'))
        });
        if !is_valid {
            bail!("`{url}` isn't an address like `https://example.com/book/`");
        }
        if !url.ends_with('/') {
            url.push('/');
        }
        Ok(BaseUrl(url))
    }
}

/// The book in one language.
pub struct Translation {
    pub language: String,
    /// The directory relative to the original, like `de/`.
    pub dir: String,
    pub pages: Vec<Page>,
}

/// Returns the content of `sitemap.xml`.
///
/// Drafts are left out, and so are pages that aren't translated, because they
/// are the same as those of the original.
pub fn render(base_url: &BaseUrl, original: &Translation, translations: &[Translation]) -> String {
    let translated_pages: Vec<HashMap<_, _>> = (translations.iter())
        .map(|book| book.pages.iter().map(|page| (&page.url, page)).collect())
        .collect();
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" \
         xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">\n",
    );
    for original_page in &original.pages {
        let translated = (translations.iter().zip(&translated_pages))
            .filter_map(|(book, pages)| Some((book, *pages.get(&original_page.url)?)))
            .filter(|(_, page)| page.source_path != original_page.source_path);
        let versions: Vec<_> = [(original, original_page)]
            .into_iter()
            .chain(translated)
            .filter(|(_, page)| !page.draft)
            .map(|(book, page)| (book, page, address(base_url, book, page)))
            .collect();

        for (_, page, url) in &versions {
            xml += &format!("  <url>\n    <loc>{url}</loc>\n");
            if let Some(date) = page.date {
                xml += &format!("    <lastmod>{date}</lastmod>\n");
            }
            // Each page has links to all versions, including itself.
            if versions.len() > 1 {
                for (book, _, url) in &versions {
                    let language = escape_html_attribute(&book.language);
                    xml += &format!(
                        "    <xhtml:link rel=\"alternate\" hreflang=\"{language}\" href=\"{url}\"/>\n"
                    );
                }
            }
            xml += "  </url>\n";
        }
    }
    xml += "</urlset>\n";
    xml
}

/// Returns the address of a page, escaped for XML.
fn address(base_url: &BaseUrl, book: &Translation, page: &Page) -> String {
    let path = if page.is_start { "" } else { &page.url };
    let path = utf8_percent_encode(path, NOT_IN_PATH);
    escape_html_attribute(&format!("{}{}{path}", base_url.0, book.dir)).into_owned()
}
