//! HTML rendering support.
//!
//! This module's primary entry point is [`render_markdown`] which will take
//! markdown text and render it to HTML. In summary, the general procedure of
//! that function is:
//!
//! 1. Use [`pulldown_cmark`] to parse the markdown and generate events.
//! 2. [`tree`] converts those events to a tree data structure.
//!      1. Parse HTML inside the markdown using [`tokenizer`].
//!      2. Apply various transformations to the tree data structure, such as adding header links.
//! 3. Serialize the tree to HTML in [`serialize()`].

use crate::locale::Locale;
use crate::utils::ToUrlPath;
use anyhow::Result;
use chrono::NaiveDate;
use content_collections::{Metadata, heading, parse_date, parse_front_matter, take_front_matter};
use diagrams::{DiagramContext, Includes};
use ego_tree::Tree;
use mdbook_core::book::Chapter;
use mdbook_core::config::{HtmlConfig, RustEdition};
use mdbook_markdown::{MarkdownOptions, new_cmark_parser};
use mdbook_renderer::RenderContext;
use std::path::{Path, PathBuf};
use tracing::subscriber::{NoSubscriber, with_default};

mod admonitions;
mod asciidoc;
mod content_collections;
mod diagrams;
mod hide_lines;
mod includes;
mod print;
mod serialize;
#[cfg(test)]
mod tests;
mod tokenizer;
mod tree;

use asciidoc::canonical;
pub use asciidoc::{AsciidocConfig, AttributeValue, IncludeScope};
pub(crate) use asciidoc::{AsciidocContext, is_asciidoc};
#[cfg(test)]
pub(crate) use asciidoc::{CAPTIONS, FOOTNOTE_TITLE};
pub(crate) use content_collections::render_content_collections;
#[cfg(feature = "search")]
pub(crate) use diagrams::is_diagram;
pub use diagrams::{DiagramRenderer, DiagramSetting, DiagramsConfig};
pub(crate) use hide_lines::{hide_lines, wrap_rust_main};
pub(crate) use print::render_print_page;
pub(crate) use serialize::serialize;
pub(crate) use tree::{Element, Node};

/// Options for converting a single chapter's markdown to HTML.
pub(crate) struct HtmlRenderOptions<'a> {
    /// Options for parsing markdown.
    pub markdown_options: MarkdownOptions,
    /// The chapter's location, relative to the `SUMMARY.md` file.
    pub path: &'a Path,
    /// The default Rust edition, used to set the proper class on the code blocks.
    pub edition: Option<RustEdition>,
    /// The [`HtmlConfig`], whose options affect how the HTML is generated.
    pub config: &'a HtmlConfig,
    /// Set if the chapter is AsciiDoc instead of markdown.
    pub asciidoc: Option<AsciidocContext<'a>>,
    /// The language of generated texts.
    pub locale: Locale,
}

impl<'a> HtmlRenderOptions<'a> {
    /// Creates a new [`HtmlRenderOptions`].
    pub(crate) fn new(
        path: &'a Path,
        config: &'a HtmlConfig,
        edition: Option<RustEdition>,
    ) -> HtmlRenderOptions<'a> {
        let mut markdown_options = MarkdownOptions::default();
        markdown_options.smart_punctuation = config.smart_punctuation;
        markdown_options.definition_lists = config.definition_lists;
        markdown_options.admonitions = config.admonitions;
        HtmlRenderOptions {
            markdown_options,
            path,
            edition,
            config,
            asciidoc: None,
            locale: Locale::default(),
        }
    }
}

/// Renders markdown to HTML.
pub(crate) fn render_markdown(text: &str, options: &HtmlRenderOptions<'_>) -> String {
    let tree = build_tree(text, options);
    let mut output = String::new();
    serialize::serialize(&tree, &mut output);
    output
}

/// Renders markdown to a [`Tree`].
fn build_tree(text: &str, options: &HtmlRenderOptions<'_>) -> Tree<Node> {
    let events = new_cmark_parser(text, &options.markdown_options);
    tree::MarkdownTreeBuilder::build(options, events)
}

/// The parsed chapter, and some information about the chapter.
pub(crate) struct ChapterTree<'book> {
    pub(crate) chapter: &'book Chapter,
    /// The path to the chapter relative to the root with the `.html` extension.
    pub(crate) html_path: PathBuf,
    /// The chapter tree.
    pub(crate) tree: Tree<Node>,
    /// What the chapter says about itself.
    pub(crate) metadata: Metadata,
    /// Whether the chapter has diagrams, which need their stylesheet.
    pub(crate) has_diagrams: bool,
    /// Whether the chapter has diagrams for the browser, which need Pele.
    pub(crate) has_mermaid: bool,
}

/// Creates all of the [`ChapterTree`]s for the book.
///
/// `front_matter` is whether Markdown chapters can start with metadata.
pub(crate) fn build_trees<'book>(
    ctx: &'book RenderContext,
    html_config: &HtmlConfig,
    asciidoc: &AsciidocConfig,
    front_matter: bool,
    diagrams: &DiagramsConfig,
    locale: Locale,
    src_dir: &Path,
) -> Vec<ChapterTree<'book>> {
    ctx.book
        .chapters()
        .map(|ch| {
            let path = ch.path.as_ref().unwrap();
            let html_path = ch.path.as_ref().unwrap().with_extension("html");
            let mut options = HtmlRenderOptions::new(path, html_config, ctx.config.rust.edition);
            options.locale = locale;
            let source_path = ch.source_path.as_deref().unwrap_or(path);
            if is_asciidoc(source_path) {
                options.asciidoc = Some(AsciidocContext {
                    config: asciidoc,
                    diagrams,
                    root: &ctx.root,
                    src_dir,
                    source_path,
                });
            }
            let (mut tree, metadata) = match &options.asciidoc {
                Some(ctx) => asciidoc::build_tree(&ch.content, ctx, &options),
                None if front_matter => {
                    let (metadata, content) = take_front_matter(&ch.content, source_path);
                    (build_tree(content, &options), metadata)
                }
                None => (build_tree(&ch.content, &options), Metadata::default()),
            };
            let mut chapter_dir = canonical(&src_dir.join(source_path));
            chapter_dir.pop();
            let diagram_ctx = DiagramContext {
                config: diagrams,
                source_path,
                includes: Includes {
                    root: canonical(&ctx.root),
                    chapter_dir,
                    scope: asciidoc.safe_mode,
                },
            };
            let found = diagrams::convert_code_blocks(&mut tree, &diagram_ctx);

            ChapterTree {
                chapter: ch,
                html_path,
                tree,
                metadata,
                has_diagrams: found.any,
                has_mermaid: found.browser,
            }
        })
        .collect()
}

/// A page of a rendered book.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Page {
    /// The address, relative to the root of the book.
    pub url: String,
    /// Whether `index.html` is the same page.
    pub is_start: bool,
    /// The chapter's source file, relative to the source directory.
    pub source_path: Option<PathBuf>,
    /// The date in the header or the front matter.
    pub date: Option<NaiveDate>,
    /// Whether the chapter isn't finished yet.
    pub draft: bool,
}

impl Page {
    pub(crate) fn new(chapter_tree: &ChapterTree<'_>, is_start: bool) -> Page {
        let metadata = &chapter_tree.metadata;
        let date = metadata.date.as_deref().and_then(parse_date);
        Page {
            url: chapter_tree.html_path.to_url_path(),
            is_start,
            source_path: chapter_tree.chapter.source_path.clone(),
            date: date.map(|date| date.date_naive()),
            draft: metadata.draft.unwrap_or_default(),
        }
    }
}

/// What a chapter says about itself, for chapters that aren't in `SUMMARY.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ChapterInfo {
    /// The title in the front matter, or the heading.
    pub title: Option<String>,
    /// Whether the chapter isn't finished yet.
    pub draft: bool,
}

impl ChapterInfo {
    /// Reads the header or the front matter of a chapter.
    ///
    /// `source_path` is relative to `src_dir`, and `root` is the directory of
    /// the book. Returns an error if the front matter isn't valid, because the
    /// chapter could be a draft.
    pub fn read(
        text: &str,
        source_path: &Path,
        root: &Path,
        src_dir: &Path,
        asciidoc: &AsciidocConfig,
    ) -> Result<ChapterInfo> {
        let html_config = HtmlConfig::default();
        let options = HtmlRenderOptions::new(source_path, &html_config, None);
        // The warnings are reported when the chapter is rendered.
        let (tree, metadata) = with_default(NoSubscriber::new(), || {
            if is_asciidoc(source_path) {
                let ctx = AsciidocContext {
                    config: asciidoc,
                    diagrams: &DiagramsConfig::default(),
                    root,
                    src_dir,
                    source_path,
                };
                Ok(asciidoc::build_tree(text, &ctx, &options))
            } else {
                parse_front_matter(text)
                    .map(|(metadata, text)| (build_tree(text, &options), metadata))
            }
        })?;
        Ok(ChapterInfo {
            title: metadata.title.or_else(|| heading(&tree)),
            draft: metadata.draft.unwrap_or_default(),
        })
    }
}
