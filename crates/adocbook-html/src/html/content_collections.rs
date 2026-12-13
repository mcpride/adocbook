//! The list of all chapters with their metadata (adocBook).
//!
//! The format is that of the preprocessor `mdbook-content-collections`. The
//! metadata of AsciiDoc chapters comes from their header, see
//! [`asciidoc`](super::asciidoc). Markdown doesn't have anything like it, so
//! Markdown chapters can start with front matter:
//!
//! ```yaml
//! ---
//! date: 2026-12-12
//! collection: blog
//! ---
//! ```

use super::asciidoc::text_of;
use super::{ChapterTree, Element, Node, serialize};
use crate::utils::ToUrlPath;
use anyhow::{Context, Result};
use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use ego_tree::{NodeMut, NodeRef, Tree};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::path::Path;
use tracing::warn;
use yaml_serde::Value;

/// The number of paragraphs in a preview.
const PREVIEW_PARAGRAPHS: usize = 3;
/// The length of a preview in characters, unless its first paragraph is longer.
const PREVIEW_LENGTH: usize = 800;

/// What a chapter says about itself.
#[derive(Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(crate) struct Metadata {
    /// The default is the heading of the chapter.
    pub(crate) title: Option<String>,
    pub(crate) date: Option<String>,
    pub(crate) author: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) collection: Option<String>,
    pub(crate) tags: Option<Vec<String>>,
    pub(crate) draft: Option<bool>,
}

/// A chapter in `content-collections.json`.
#[derive(Serialize)]
struct Entry<'a> {
    /// The path in `SUMMARY.md`.
    path: String,
    /// The page, relative to `content-collections.json`.
    url: String,
    title: String,
    date: Option<DateTime<Utc>>,
    author: Option<&'a str>,
    description: Option<&'a str>,
    collection: Option<&'a str>,
    tags: &'a [String],
    draft: bool,
    preview_html: String,
}

/// Returns the content of `content-collections.json`.
///
/// The chapters with the latest dates are first, those without a date are last.
pub(crate) fn render_content_collections(chapter_trees: &[ChapterTree<'_>]) -> Result<String> {
    let mut entries: Vec<_> = chapter_trees.iter().map(entry).collect();
    entries.sort_by_key(|entry| Reverse(entry.date));
    let index = serde_json::json!({ "entries": entries });
    Ok(serde_json::to_string_pretty(&index)?)
}

fn entry<'a>(chapter_tree: &'a ChapterTree<'_>) -> Entry<'a> {
    let ChapterTree {
        chapter,
        html_path,
        tree,
        metadata,
        ..
    } = chapter_tree;
    let path = chapter.path.as_deref().unwrap_or(html_path);
    let date = metadata.date.as_deref().and_then(|text| {
        let date = parse_date(text);
        // Other chapters don't need a date that can be sorted.
        if date.is_none() && metadata.collection.is_some() {
            let source_path = chapter.source_path.as_deref().unwrap_or(path);
            warn!(
                "{}: the date `{text}` is ignored, because it isn't like `2026-12-31`",
                source_path.to_url_path()
            );
        }
        date
    });
    let title = (metadata.title.clone())
        .or_else(|| heading(tree))
        .unwrap_or_else(|| chapter.name.clone());
    Entry {
        path: path.to_url_path(),
        url: html_path.to_url_path(),
        title,
        date,
        author: metadata.author.as_deref(),
        description: metadata.description.as_deref(),
        collection: metadata.collection.as_deref(),
        tags: metadata.tags.as_deref().unwrap_or_default(),
        draft: metadata.draft.unwrap_or_default(),
        preview_html: preview(tree),
    }
}

/// Parses a date like `2026-12-31` or `2026-12-31T10:30:00Z`.
pub(super) fn parse_date(text: &str) -> Option<DateTime<Utc>> {
    if let Ok(date) = DateTime::parse_from_rfc3339(text) {
        return Some(date.to_utc());
    }
    let date = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    Some(date.and_time(NaiveTime::MIN).and_utc())
}

pub(super) fn heading(tree: &Tree<Node>) -> Option<String> {
    tree.root()
        .descendants()
        .find(|node| is_element(*node, |name| name == "h1"))
        .map(text_of)
        .filter(|text| !text.is_empty())
}

/// Returns the first paragraphs of a chapter.
///
/// They don't have links and images, because these wouldn't work on pages in
/// other directories, or if the preview itself is in a link.
fn preview(tree: &Tree<Node>) -> String {
    let mut preview = Tree::new(Node::Fragment);
    let mut length = 0;
    let paragraphs = tree.root().descendants().filter(|node| {
        let is_nested = |name: &str| {
            matches!(
                name,
                "aside" | "blockquote" | "dd" | "details" | "li" | "table"
            )
        };
        is_element(*node, |name| name == "p")
            && !node.ancestors().any(|node| is_element(node, is_nested))
            && !text_of(*node).is_empty()
    });
    for paragraph in paragraphs.take(PREVIEW_PARAGRAPHS) {
        let is_first = length == 0;
        length += text_of(paragraph).chars().count();
        if !is_first && length > PREVIEW_LENGTH {
            break;
        }
        let mut root = preview.root_mut();
        let mut copy = root.append(Node::Element(Element::new("p")));
        copy_text(paragraph, &mut copy);
    }
    let mut html = String::new();
    serialize(&preview, &mut html);
    html.trim_end().to_owned()
}

/// Copies the text in a node with its formatting.
fn copy_text(from: NodeRef<'_, Node>, to: &mut NodeMut<'_, Node>) {
    for child in from.children() {
        match child.value() {
            Node::Text(text) => {
                to.append(Node::Text(text.clone()));
            }
            Node::Element(el) => match el.name() {
                "script" | "style" => {}
                // The number of a footnote
                "sup" if el.attr("class").is_some_and(|c| c.starts_with("footnote")) => {}
                "b" | "br" | "code" | "del" | "em" | "i" | "kbd" | "mark" | "s" | "small"
                | "strong" | "sub" | "sup" | "u" => {
                    let mut copy = to.append(Node::Element(Element::new(el.name())));
                    copy_text(child, &mut copy);
                }
                _ => copy_text(child, to),
            },
            Node::Fragment => copy_text(child, to),
            Node::Comment(_) | Node::RawData(_) => {}
        }
    }
}

fn is_element(node: NodeRef<'_, Node>, filter: impl Fn(&str) -> bool) -> bool {
    node.value()
        .as_element()
        .is_some_and(|el| filter(el.name()))
}

/// Returns the front matter of a Markdown chapter, and the text after it.
///
/// It's left in the text if it isn't valid.
pub(super) fn take_front_matter<'a>(text: &'a str, source_path: &Path) -> (Metadata, &'a str) {
    parse_front_matter(text).unwrap_or_else(|e| {
        warn!("{}: {e:#}", source_path.to_url_path());
        (Metadata::default(), text)
    })
}

/// Like [`take_front_matter`], but returns an error if it isn't valid.
pub(super) fn parse_front_matter(text: &str) -> Result<(Metadata, &str)> {
    let Some((yaml, rest)) = split_front_matter(text) else {
        return Ok((Metadata::default(), text));
    };
    match yaml_serde::from_str(yaml) {
        Ok(metadata) => Ok((metadata, rest)),
        Err(e) => match yaml_serde::from_str(yaml) {
            Err(_) | Ok(Value::Mapping(_)) => Err(e).context("the front matter isn't valid"),
            // It's only text between two thematic breaks.
            Ok(_) => Ok((Metadata::default(), text)),
        },
    }
}

/// Splits a text at the two lines with `---`.
fn split_front_matter(text: &str) -> Option<(&str, &str)> {
    let mut lines = text.split_inclusive('\n');
    let is_delimiter = |line: &str| line.trim_end() == "---";
    let start = lines.next().filter(|line| is_delimiter(line))?.len();
    let mut end = start;
    for line in lines {
        if is_delimiter(line) {
            return Some((&text[start..end], &text[end + line.len()..]));
        }
        end += line.len();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter() {
        let take = |text| take_front_matter(text, Path::new("test.md"));
        let (metadata, rest) = take(
            "---\r\ntitle: \"A: B\"\r\ndate: 2026-12-12\r\ntags: [a, b]\r\ndraft: true\r\n\
             language: en\r\n---\r\n# Text\r\n",
        );
        let expected = Metadata {
            title: Some("A: B".to_owned()),
            date: Some("2026-12-12".to_owned()),
            tags: Some(vec!["a".to_owned(), "b".to_owned()]),
            draft: Some(true),
            ..Default::default()
        };
        assert_eq!(metadata, expected);
        assert_eq!(rest, "# Text\r\n");
        assert_eq!(take("---\n---\nText"), (Metadata::default(), "Text"));

        for text in [
            "",
            "Text\n\n---\na: b\n---\n",
            // Not closed
            "---\ntitle: A\n",
            // Thematic breaks
            "---\n\nText\n\n---\n",
            // Invalid
            "---\ntitle: A: B\n---\n",
            "---\ntags: 1\n---\n",
        ] {
            assert_eq!(take(text), (Metadata::default(), text));
        }
    }

    #[test]
    fn dates() {
        let parse = |text| parse_date(text).map(|date| format!("{date:?}"));
        let expected = |text: &str| Some(text.to_owned());
        assert_eq!(parse("2026-12-31"), expected("2026-12-31T00:00:00Z"));
        assert_eq!(
            parse("2026-12-31T00:30:00+01:00"),
            expected("2026-12-30T23:30:00Z")
        );
        assert_eq!(parse("2026-02-30"), None);
        assert_eq!(parse("31. Dezember 2026"), None);
    }
}
