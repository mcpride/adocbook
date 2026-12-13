//! Books in several languages.
//!
//! The translation of a file is next to the original, with the language in its
//! name: `index.de.adoc` is the German translation of `index.adoc`. The chapters
//! of the book are always those of `SUMMARY.md`; a translated `SUMMARY.de.md`
//! only changes their names. Whatever isn't translated is taken from the
//! original.

use crate::auto_chapters;
use crate::sitemap::{self, BaseUrl, Translation};
use adocbook_html::{AsciidocConfig, AttributeValue, ChapterInfo, HtmlHandlebars, Page};
use anyhow::{Context, Result, bail};
use mdbook_core::book::Chapter;
use mdbook_core::config::Config;
use mdbook_core::utils::fs;
use mdbook_driver::MDBook;
use mdbook_renderer::{RenderContext, Renderer};
use mdbook_summary::{Summary, SummaryItem, parse_summary};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use tracing::info;

/// The `[language]` table in `book.toml`: a table for each language that the
/// book is translated to.
pub type Languages = BTreeMap<String, Language>;

/// The settings that differ from the original in a language.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "kebab-case", deny_unknown_fields)]
pub struct Language {
    title: Option<String>,
    description: Option<String>,
    asciidoc: LanguageAsciidoc,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "kebab-case", deny_unknown_fields)]
struct LanguageAsciidoc {
    attributes: BTreeMap<String, AttributeValue>,
}

/// Checks that the languages can be used for the names of files.
pub fn check(languages: &Languages, config: &Config, book_dir: &Path) -> Result<()> {
    for code in languages.keys() {
        if code.is_empty() || !code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            bail!("`{code}` in `[language.{code}]` isn't a language code");
        }
        if config.book.language.as_ref() == Some(code) {
            bail!(
                "`[language.{code}]` can't be used, because `{code}` is already the language of the \
                 book"
            );
        }
        let dir = config.book.src.join(code);
        if book_dir.join(&dir).exists() {
            bail!(
                "`{}` can't exist, because the book in `[language.{code}]` is written to a \
                 directory with the same name",
                dir.display()
            );
        }
    }
    Ok(())
}

/// The HTML renderer for a book in one or more languages.
///
/// The translations are rendered to directories in the directory of the
/// original, like `book/de`.
#[derive(Default)]
pub struct HtmlRenderer {
    pub asciidoc: AsciidocConfig,
    pub languages: Languages,
    /// `hidden-chapters` in `[output.html]`.
    pub hidden_chapters: Vec<String>,
    /// The chapters that aren't in `SUMMARY.md`.
    pub auto_chapters: Vec<Chapter>,
    /// Whether `auto_chapters` can be drafts.
    pub show_drafts: bool,
    /// Whether Markdown chapters can start with front matter.
    pub front_matter: bool,
    /// `content-collections` in `[output.html]`.
    pub content_collections: bool,
    /// `sitemap` in `[output.html]`.
    pub sitemap: Option<BaseUrl>,
    /// `mermaid` in `[output.html]`, whether there are Mermaid diagrams. They
    /// are on by default.
    pub mermaid: Option<bool>,
}

impl Renderer for HtmlRenderer {
    fn name(&self) -> &str {
        "html"
    }

    fn render(&self, ctx: &RenderContext) -> Result<()> {
        let links = self
            .languages
            .keys()
            .map(|code| (code.clone(), format!("{code}/")));
        let pages = HtmlHandlebars::new()
            .with_asciidoc(self.asciidoc.clone())
            .with_languages(links.collect())
            .with_hidden_chapters(self.hidden_chapters.clone())
            .with_unlisted_chapters(self.auto_chapter_paths().cloned().collect())
            .with_front_matter(self.front_matter)
            .with_content_collections(self.content_collections)
            .with_mermaid(self.mermaid.unwrap_or(true))
            .render_pages(ctx)?;

        let mut translations = Vec::new();
        for (code, language) in &self.languages {
            let pages = self
                .render_translation(ctx, code, language)
                .with_context(|| format!("Unable to build the book in the language `{code}`"))?;
            translations.push(Translation {
                language: code.clone(),
                dir: format!("{code}/"),
                pages,
            });
        }

        if let Some(base_url) = &self.sitemap {
            let original = Translation {
                language: ctx.config.book.language.clone().unwrap_or_default(),
                dir: String::new(),
                pages,
            };
            let sitemap = sitemap::render(base_url, &original, &translations);
            fs::write(ctx.destination.join("sitemap.xml"), sitemap)?;
        }
        Ok(())
    }
}

impl HtmlRenderer {
    fn render_translation(
        &self,
        original: &RenderContext,
        code: &str,
        language: &Language,
    ) -> Result<Vec<Page>> {
        info!("Building the book in the language `{code}`");
        let src_dir = original.source_dir();
        let config = translate_config(&original.config, code, language)?;
        let summary = load_summary(&src_dir, code)?;
        let mut book = MDBook::load_with_config_and_summary(&original.root, config, summary)?;
        for chapter in &self.auto_chapters {
            book.book.push_item(chapter.clone());
        }
        let mut asciidoc = self.asciidoc.clone();
        asciidoc
            .attributes
            .extend(language.asciidoc.attributes.clone());
        let chapters = self.translate_chapters(&mut book, code, &asciidoc)?;
        translate_search(&mut book.config, &chapters)?;
        let unlisted_chapters = self
            .auto_chapter_paths()
            .map(|path| chapters.get(path).unwrap_or(path).clone())
            .collect();

        // This is like `MDBook::execute_build_process`, but with another
        // destination.
        let (preprocessed_book, preprocess_ctx) = book.preprocess_book(self)?;
        let mut ctx = RenderContext::new(
            book.root,
            preprocessed_book,
            book.config,
            original.destination.join(code),
        );
        ctx.chapter_titles
            .extend(preprocess_ctx.chapter_titles.borrow_mut().drain());

        let original_code = original.config.book.language.clone().unwrap_or_default();
        let others = self.languages.keys().filter(|other| *other != code);
        let mut links = vec![(original_code, "../".to_owned())];
        links.extend(others.map(|other| (other.clone(), format!("../{other}/"))));

        HtmlHandlebars::new()
            .with_asciidoc(asciidoc)
            .with_languages(links)
            .with_hidden_chapters(self.hidden_chapters.clone())
            .with_unlisted_chapters(unlisted_chapters)
            .with_front_matter(self.front_matter)
            .with_content_collections(self.content_collections)
            .with_mermaid(self.mermaid.unwrap_or(true))
            .render_pages(&ctx)
    }

    /// Replaces the chapters by their translations.
    ///
    /// Returns the source files of the translated chapters with those of their
    /// translations.
    fn translate_chapters(
        &self,
        book: &mut MDBook,
        code: &str,
        asciidoc: &AsciidocConfig,
    ) -> Result<BTreeMap<PathBuf, PathBuf>> {
        let root = &book.root;
        let src_dir = book.source_dir();
        let mut translated = BTreeMap::new();
        let mut missing = Vec::new();
        let mut translate = |chapter: &mut Chapter| -> Result<()> {
            let Some(original) = chapter.source_path.clone() else {
                return Ok(());
            };
            let extension = original.extension().unwrap_or_default().to_string_lossy();
            let translation = original.with_extension(format!("{code}.{extension}"));
            if !src_dir.join(&translation).exists() {
                missing.push(original.display().to_string());
                return Ok(());
            }
            let content = auto_chapters::read(&src_dir.join(&translation))?;
            // The names of the others are in `SUMMARY.md`.
            if self.auto_chapter_paths().any(|path| *path == original) {
                let info = ChapterInfo::read(&content, &translation, root, &src_dir, asciidoc)
                    .with_context(|| format!("Unable to add `{}`", translation.display()))?;
                if info.draft && !self.show_drafts {
                    missing.push(original.display().to_string());
                    return Ok(());
                }
                if let Some(title) = info.title {
                    chapter.name = title;
                }
            }
            chapter.content = content;
            chapter.source_path = Some(translation.clone());
            translated.insert(original, translation);
            Ok(())
        };
        let mut result = Ok(());
        book.book.for_each_chapter_mut(|chapter| {
            if result.is_ok() {
                result = translate(chapter);
            }
        });
        result?;
        if !missing.is_empty() {
            info!(
                "Chapters that aren't translated to `{code}`: {}",
                missing.join(", ")
            );
        }
        Ok(translated)
    }

    /// Returns the source files of the chapters that aren't in `SUMMARY.md`.
    fn auto_chapter_paths(&self) -> impl Iterator<Item = &PathBuf> {
        (self.auto_chapters.iter()).filter_map(|chapter| chapter.source_path.as_ref())
    }
}

fn translate_config(original: &Config, code: &str, language: &Language) -> Result<Config> {
    let mut config = original.clone();
    config.book.language = Some(code.to_owned());
    // It's derived from the language.
    config.book.text_direction = None;
    if let Some(title) = &language.title {
        config.book.title = Some(title.clone());
    }
    if let Some(description) = &language.description {
        config.book.description = Some(description.clone());
    }
    let site_url = config.html_config().and_then(|html| html.site_url);
    let site_url = site_url.as_deref().unwrap_or("/").trim_end_matches('/');
    config.set("output.html.site-url", format!("{site_url}/{code}/"))?;
    Ok(config)
}

/// Loads `SUMMARY.md` with the names of the translated one.
fn load_summary(src_dir: &Path, code: &str) -> Result<Summary> {
    let load = |path: PathBuf| {
        let content = fs::read_to_string(&path)?;
        parse_summary(&content)
            .with_context(|| format!("Summary parsing failed for `{}`", path.display()))
    };
    let mut summary = load(src_dir.join("SUMMARY.md"))?;
    let translation = src_dir.join(format!("SUMMARY.{code}.md"));
    if translation.exists() {
        let mut names = HashMap::new();
        for_each_name(&mut load(translation)?, &mut |key, name| {
            names.insert(key, name.clone());
        });
        for_each_name(&mut summary, &mut |key, name| {
            if let Some(translation) = names.remove(&key) {
                *name = translation;
            }
        });
    }
    Ok(summary)
}

/// Identifies an item of `SUMMARY.md` that has a name.
#[derive(PartialEq, Eq, Hash)]
enum NameKey {
    Chapter(PathBuf),
    /// The position among the drafts.
    Draft(usize),
    /// The position among the titles of parts.
    Part(usize),
}

fn for_each_name(summary: &mut Summary, f: &mut dyn FnMut(NameKey, &mut String)) {
    fn visit(
        items: &mut [SummaryItem],
        drafts: &mut usize,
        parts: &mut usize,
        f: &mut dyn FnMut(NameKey, &mut String),
    ) {
        for item in items {
            match item {
                SummaryItem::Link(link) => {
                    let key = match &link.location {
                        Some(location) => NameKey::Chapter(location.clone()),
                        None => {
                            *drafts += 1;
                            NameKey::Draft(*drafts)
                        }
                    };
                    f(key, &mut link.name);
                    visit(&mut link.nested_items, drafts, parts, f);
                }
                SummaryItem::PartTitle(title) => {
                    *parts += 1;
                    f(NameKey::Part(*parts), title);
                }
                _ => {}
            }
        }
    }

    let (mut drafts, mut parts) = (0, 0);
    for items in [
        &mut summary.prefix_chapters,
        &mut summary.numbered_chapters,
        &mut summary.suffix_chapters,
    ] {
        visit(items, &mut drafts, &mut parts, f);
    }
}

/// Adjusts the search settings of chapters, which refer to their source files.
fn translate_search(config: &mut Config, chapters: &BTreeMap<PathBuf, PathBuf>) -> Result<()> {
    let Some(mut search) = config.html_config().and_then(|html| html.search) else {
        return Ok(());
    };
    for (original, translation) in chapters {
        if let Some(settings) = search.chapter.remove(&*original.to_string_lossy()) {
            let translation = translation.to_string_lossy().into_owned();
            search.chapter.insert(translation, settings);
        }
    }
    config.set("output.html.search", search)
}
