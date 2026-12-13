//! Loading of books with support for AsciiDoc and several languages.

use crate::auto_chapters;
use crate::language::{self, HtmlRenderer};
use crate::sitemap::BaseUrl;
use adocbook_html::DiagramsConfig;
use anyhow::{Context, Result};
use mdbook_core::config::Config;
use mdbook_core::utils::fs;
use mdbook_driver::MDBook;
use mdbook_summary::{SummaryItem, parse_summary};
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::path::Path;
use tracing::debug;

/// Loads a book from its root directory.
///
/// This is like [`MDBook::load`], but uses the HTML renderer of adocBook, and
/// adds the chapters in `auto-chapters`. `show_drafts` is whether these can be
/// drafts.
pub fn load(book_dir: &Path, show_drafts: bool) -> Result<MDBook> {
    let (mut config, mut renderer, auto_chapters) = load_config(&book_dir.join("book.toml"))?;
    config.update_from_env()?;
    language::check(&renderer.languages, &config, book_dir)?;

    if config.build.create_missing {
        create_missing(&book_dir.join(&config.book.src))?;
    }

    // `html` is the default if there isn't any renderer.
    let outputs = config.outputs::<toml::Value>().unwrap_or_default();
    let has_html = outputs.is_empty() || outputs.contains_key("html");

    let mut book = MDBook::load_with_config(book_dir, config)?;
    if has_html {
        renderer.show_drafts = show_drafts;
        renderer.auto_chapters = auto_chapters::find(&book, &auto_chapters, &renderer)?;
        for chapter in &renderer.auto_chapters {
            book.book.push_item(chapter.clone());
        }
        // Replaces mdBook's renderer, because it has the same name.
        book.with_renderer(renderer);
    }
    Ok(book)
}

/// Loads `book.toml`.
///
/// The tables and settings of adocBook have to be removed, because mdBook
/// doesn't accept unknown ones. They are for the renderer, except for the
/// patterns in `auto-chapters`.
fn load_config(path: &Path) -> Result<(Config, HtmlRenderer, Vec<String>)> {
    if !path.exists() {
        return Ok(Default::default());
    }
    let content = fs::read_to_string(path)?;
    let invalid_config = || format!("Invalid configuration file `{}`", path.display());
    let mut table: toml::Table = toml::from_str(&content).with_context(invalid_config)?;
    let auto_chapters: Vec<String> =
        take_html_setting(&mut table, "auto-chapters").with_context(invalid_config)?;
    let content_collections =
        take_html_setting(&mut table, "content-collections").with_context(invalid_config)?;
    let sitemap: Option<BaseUrl> =
        take_html_setting(&mut table, "sitemap").with_context(invalid_config)?;
    let diagrams: DiagramsConfig =
        take_html_setting(&mut table, "diagrams").with_context(invalid_config)?;
    diagrams.check().with_context(invalid_config)?;
    let renderer = HtmlRenderer {
        asciidoc: take_table(&mut table, "asciidoc").with_context(invalid_config)?,
        languages: take_table(&mut table, "language").with_context(invalid_config)?,
        hidden_chapters: take_html_setting(&mut table, "hidden-chapters")
            .with_context(invalid_config)?,
        front_matter: content_collections || sitemap.is_some() || !auto_chapters.is_empty(),
        content_collections,
        sitemap,
        diagrams,
        ..Default::default()
    };
    let config = table.try_into().with_context(invalid_config)?;
    Ok((config, renderer, auto_chapters))
}

/// Takes a setting out of `[output.html]`.
fn take_html_setting<T: DeserializeOwned + Default>(
    table: &mut toml::Table,
    name: &str,
) -> Result<T> {
    let html = (table.get_mut("output"))
        .and_then(|output| output.as_table_mut())
        .and_then(|output| output.get_mut("html"))
        .and_then(|html| html.as_table_mut());
    match html.and_then(|html| html.remove(name)) {
        Some(value) => value
            .try_into()
            .with_context(|| format!("Invalid `output.html.{name}`")),
        None => Ok(T::default()),
    }
}

fn take_table<T: DeserializeOwned + Default>(table: &mut toml::Table, name: &str) -> Result<T> {
    match table.remove(name) {
        Some(value) => value
            .try_into()
            .with_context(|| format!("Invalid `{name}` table")),
        None => Ok(T::default()),
    }
}

/// Creates missing AsciiDoc chapters.
///
/// mdBook also creates them, but with a Markdown heading.
fn create_missing(src_dir: &Path) -> Result<()> {
    let Ok(summary) = fs::read_to_string(src_dir.join("SUMMARY.md")) else {
        // mdBook reports the error.
        return Ok(());
    };
    let Ok(summary) = parse_summary(&summary) else {
        return Ok(());
    };
    let mut missing = BTreeMap::new();
    let mut items: Vec<_> = [
        &summary.prefix_chapters,
        &summary.numbered_chapters,
        &summary.suffix_chapters,
    ]
    .into_iter()
    .flatten()
    .collect();
    while let Some(item) = items.pop() {
        let SummaryItem::Link(link) = item else {
            continue;
        };
        items.extend(&link.nested_items);
        if let Some(location) = &link.location
            && location
                .extension()
                .is_some_and(|ext| ext == "adoc" || ext == "asciidoc")
        {
            let path = src_dir.join(location);
            if !path.exists() {
                missing.insert(path, &link.name);
            }
        }
    }
    for (path, name) in missing {
        debug!("Creating missing file {}", path.display());
        fs::write(&path, format!("= {name}\n"))?;
    }
    Ok(())
}
