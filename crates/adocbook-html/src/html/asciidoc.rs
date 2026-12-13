//! AsciiDoc support (adocBook).
//!
//! Chapters whose source file is AsciiDoc are converted to HTML with
//! [`asciidoc_html5`]. The HTML is then parsed into the same [`Tree`] that the
//! Markdown path produces, so that search, the print page and header links work
//! for both formats.
//!
//! The HTML follows Asciidoctor's `html5` backend. [`adapt_tree`] adjusts the
//! places where that markup doesn't fit mdBook's stylesheet.

use super::HtmlRenderOptions;
use super::admonitions::select_tag;
use super::content_collections::Metadata;
use super::diagrams::{self, DiagramsConfig};
use super::includes::IncludeHandler;
use super::tree::{self, Element, Node};
use crate::locale::Locale;
use crate::utils::ToUrlPath;
use asciidoc_html5::{Document, Options, SafeMode};
use asciidoc_parser::document::InterpretedValue;
use asciidoc_parser::warnings::WarningSeverity;
use ego_tree::{NodeId, NodeRef, Tree};
use pulldown_cmark::BlockQuoteKind;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tracing::warn;

/// The `[asciidoc]` table in `book.toml`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "kebab-case", deny_unknown_fields)]
#[non_exhaustive]
pub struct AsciidocConfig {
    /// Controls which files `include::` may read.
    pub safe_mode: IncludeScope,
    /// Document attributes that are set for every chapter.
    pub attributes: BTreeMap<String, AttributeValue>,
}

/// The captions that AsciiDoc adds, with the attributes that set them.
pub(crate) const CAPTIONS: [(&str, &str); 9] = [
    ("note-caption", "Note"),
    ("tip-caption", "Tip"),
    ("important-caption", "Important"),
    ("warning-caption", "Warning"),
    ("caution-caption", "Caution"),
    ("appendix-caption", "Appendix"),
    ("example-caption", "Example"),
    ("figure-caption", "Figure"),
    ("table-caption", "Table"),
];

/// The tooltip that AsciiDoc adds to footnotes.
pub(crate) const FOOTNOTE_TITLE: &str = "View footnote.";

/// Which files `include::` may read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum IncludeScope {
    /// Only files below the book's root directory.
    #[default]
    Safe,
    /// Any file.
    Unsafe,
    /// No files; includes are turned into links.
    Secure,
}

/// The value of a document attribute.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum AttributeValue {
    /// `true` sets the attribute, `false` unsets it.
    Flag(bool),
    /// An integer value.
    Integer(i64),
    /// A text value. A trailing `@` allows the chapter to override the value.
    Text(String),
}

/// What is needed to convert a chapter from AsciiDoc.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AsciidocContext<'a> {
    /// The `[asciidoc]` configuration.
    pub(crate) config: &'a AsciidocConfig,
    /// The `[output.html.diagrams]` configuration.
    pub(crate) diagrams: &'a DiagramsConfig,
    /// The book's root directory, the boundary for includes.
    pub(crate) root: &'a Path,
    /// The directory with the chapter sources.
    pub(crate) src_dir: &'a Path,
    /// The chapter's source file, relative to `src_dir`.
    ///
    /// This is different from the chapter's path if a preprocessor renamed the
    /// chapter, like `index` which renames `README.adoc` to `index.md`.
    pub(crate) source_path: &'a Path,
}

impl AsciidocContext<'_> {
    /// Returns the directory of the chapter's source file.
    fn chapter_dir(&self) -> PathBuf {
        let mut path = canonical(&self.src_dir.join(self.source_path));
        path.pop();
        path
    }
}

/// Returns whether a file is AsciiDoc, according to its extension.
pub(crate) fn is_asciidoc(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "adoc" | "asciidoc"))
}

/// Converts AsciiDoc to a [`Tree`], and returns the metadata in its header.
pub(super) fn build_tree(
    text: &str,
    ctx: &AsciidocContext<'_>,
    options: &HtmlRenderOptions<'_>,
) -> (Tree<Node>, Metadata) {
    let adoc_options = adoc_options(ctx, options.locale);
    let document = asciidoc_html5::load_with(text, &adoc_options);
    report_warnings(&document, ctx);
    // Lines are only added when there are diagrams, because they are removed
    // again.
    let diagram_lines = diagrams::asciidoc_diagram_lines(&document, ctx.diagrams);
    let adoc_options = adoc_options.source_locations(!diagram_lines.is_empty());
    let html = asciidoc_html5::convert_document_with(&document, &adoc_options);
    let tree = tree::build_from_html(options, &html, |tree| {
        if !diagram_lines.is_empty() {
            diagrams::mark_asciidoc_diagrams(tree, &diagram_lines);
        }
        adapt_tree(tree, options.locale);
    });
    (tree, metadata(&document))
}

/// Returns the metadata in the header of a document.
///
/// The attributes are those of AsciiDoc, if there is one. The others have the
/// same prefix as in Antora and Jekyll AsciiDoc.
fn metadata(document: &Document<'_>) -> Metadata {
    let text = |name| match document.attribute_value(name) {
        InterpretedValue::Value(value) if !value.is_empty() => Some(unescape(&value)),
        _ => None,
    };
    Metadata {
        // It's the heading of the chapter.
        title: None,
        date: text("revdate"),
        // `authors` isn't set if the author is from `book.toml`.
        author: text("authors").or_else(|| text("author")),
        description: text("description"),
        collection: text("page-collection"),
        tags: text("page-tags").map(|tags| {
            (tags.split(',').map(str::trim))
                .filter(|tag| !tag.is_empty())
                .map(str::to_owned)
                .collect()
        }),
        draft: Some(match document.attribute_value("page-draft") {
            InterpretedValue::Value(value) => value != "false",
            InterpretedValue::Set => true,
            InterpretedValue::Unset => false,
        }),
    }
}

/// Reverts the escaping in the values of attributes.
fn unescape(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn adoc_options(ctx: &AsciidocContext<'_>, locale: Locale) -> Options {
    let safe_mode = match ctx.config.safe_mode {
        IncludeScope::Safe => SafeMode::Safe,
        IncludeScope::Unsafe => SafeMode::Unsafe,
        IncludeScope::Secure => SafeMode::Secure,
    };
    let mut options = Options::new()
        .safe_mode(safe_mode)
        .base_dir(ctx.root)
        .include_file_handler(IncludeHandler {
            root: canonical(ctx.root),
            chapter_dir: ctx.chapter_dir(),
            any_file: ctx.config.safe_mode == IncludeScope::Unsafe,
        })
        .input_file(ctx.src_dir.join(ctx.source_path))
        // mdBook expects the chapter's title as an `h1`.
        .set("showtitle")
        // Allows `ifdef::env-adocbook[]`.
        .set("env-adocbook")
        .attribute_default("icons", "font")
        // Generate the same kind of IDs as mdBook and Antora.
        .attribute_default("idprefix", "")
        .attribute_default("idseparator", "-")
        // With `mathjax-support`, mdBook only loads MathJax's TeX input.
        .attribute_default("stem", "latexmath");
    for (name, caption) in CAPTIONS {
        if let Some(translation) = locale.texts.get(caption) {
            options = options.attribute_default(name, translation);
        }
    }
    for (name, value) in &ctx.config.attributes {
        options = match value {
            AttributeValue::Flag(true) => options.set(name),
            AttributeValue::Flag(false) => options.unset(name),
            AttributeValue::Integer(value) => options.attribute(name, value.to_string()),
            AttributeValue::Text(value) => match value.strip_suffix('@') {
                Some(value) => options.attribute_default(name, value),
                None => options.attribute(name, value),
            },
        };
    }
    options
}

fn report_warnings(document: &Document<'_>, ctx: &AsciidocContext<'_>) {
    let chapter = ctx.src_dir.join(ctx.source_path);
    let chapter = relative_to_root(&chapter, ctx.root);
    let chapter_dir = ctx.chapter_dir();
    for warning in document.warnings() {
        if warning.severity < WarningSeverity::Warning {
            continue;
        }
        let (file, line) = match &warning.origin {
            Some(origin) => (origin.0.as_deref(), origin.1),
            None => {
                let origin = document.origin_of(warning.source);
                (origin.file, origin.line)
            }
        };
        let file = file.map_or_else(
            || chapter.clone(),
            // The paths of included files are relative to the chapter.
            |file| relative_to_root(&chapter_dir.join(file), ctx.root),
        );
        let message = &warning.warning;
        if file == chapter {
            warn!("{file}:{line}: {message}");
        } else {
            warn!("{file}:{line}: {message} (included in {chapter})");
        }
    }
}

pub(super) fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_owned())
}

/// Shortens a path for messages.
fn relative_to_root(path: &Path, root: &Path) -> String {
    let path = canonical(path);
    path.strip_prefix(canonical(root))
        .unwrap_or(&path)
        .to_url_path()
}

/// Adjusts Asciidoctor's markup to fit mdBook's stylesheet and scripts.
fn adapt_tree(tree: &mut Tree<Node>, locale: Locale) {
    convert_admonitions(tree);
    convert_checklists(tree);
    wrap_listings(tree);
    wrap_tables(tree);
    for value in tree.values_mut() {
        if let Node::Element(el) = value {
            rename_content_class(el);
            fix_readme_link(el);
            use_solid_icon(el);
            if el.attr("title") == Some(FOOTNOTE_TITLE) {
                el.insert_attr("title", locale.text(FOOTNOTE_TITLE).into());
            }
        }
    }
}

/// Converts admonitions to the markup mdBook uses for `> [!NOTE]`.
///
/// Asciidoctor generates a table with an icon and a content cell. Besides the
/// missing styling, its `warning` class has another meaning in mdBook.
fn convert_admonitions(tree: &mut Tree<Node>) {
    for id in find_all(tree, |el| {
        el.name() == "div" && has_class(el, "admonitionblock")
    }) {
        let node = tree.get(id).unwrap();
        let el = node.value().as_element().unwrap();
        let classes: Vec<_> = classes(el).filter(|c| *c != "admonitionblock").collect();
        let Some((name, kind)) = classes
            .iter()
            .find_map(|c| admonition_kind(c).map(|kind| (*c, kind)))
        else {
            continue;
        };
        let cell = |class| {
            node.descendants()
                .find(|n| is_element(*n, |el| el.name() == "td" && has_class(el, class)))
        };
        let (Some(icon_cell), Some(content_cell)) = (cell("icon"), cell("content")) else {
            continue;
        };

        // The caption can be translated with attributes like `note-caption`.
        let mut caption = icon_cell
            .descendants()
            .find_map(|n| n.value().as_element()?.attr("title").map(str::to_owned))
            .unwrap_or_else(|| text_of(icon_cell));
        let (class, icon, default_caption) = select_tag(kind);
        if caption.trim().is_empty() {
            caption = default_caption.to_owned();
        }

        let mut quote = Element::new("blockquote");
        let mut new_classes = format!("blockquote-tag blockquote-tag-{class}");
        for role in classes.iter().filter(|c| **c != name) {
            new_classes.push(' ');
            new_classes.push_str(role);
        }
        quote.insert_attr("class", new_classes.into());
        if let Some(id) = el.attr("id") {
            quote.insert_attr("id", id.into());
        }

        let content_id = content_cell.id();
        let old_children: Vec<_> = node.children().map(|n| n.id()).collect();
        let block_title = content_cell
            .children()
            .find(|n| is_element(*n, |el| el.name() == "div" && has_class(el, "title")))
            .map(|n| n.id());
        // A one-line admonition has its text directly in the cell.
        let is_inline = !content_cell.children().any(|n| {
            Some(n.id()) != block_title && is_element(n, |el| is_block_element(el.name()))
        });

        let title_id = new_element(tree, "p", "blockquote-tag-title");
        let svg = format!(r#"<svg viewBox="0 0 16 16" width="18" height="18">{icon}</svg>"#);
        let mut title = tree.get_mut(title_id).unwrap();
        title.append(Node::RawData(svg.into()));
        let mut label = title.append(Node::Element(Element::new("span")));
        label.append(Node::Text(caption.into()));
        if let Some(block_title) = block_title {
            label.append(Node::Text(": ".into()));
            label.reparent_from_id_append(block_title);
            tree.get_mut(block_title).unwrap().detach();
        }

        let body_id = if is_inline {
            let body_id = new_element(tree, "p", "");
            let mut body = tree.get_mut(body_id).unwrap();
            body.reparent_from_id_append(content_id);
            Some(body_id)
        } else {
            None
        };

        let mut node = tree.get_mut(id).unwrap();
        *node.value() = Node::Element(quote);
        node.append_id(title_id);
        match body_id {
            Some(body_id) => {
                node.append_id(body_id);
            }
            None => {
                node.reparent_from_id_append(content_id);
            }
        }
        for child in old_children {
            tree.get_mut(child).unwrap().detach();
        }
    }
}

fn admonition_kind(class: &str) -> Option<BlockQuoteKind> {
    Some(match class {
        "note" => BlockQuoteKind::Note,
        "tip" => BlockQuoteKind::Tip,
        "important" => BlockQuoteKind::Important,
        "warning" => BlockQuoteKind::Warning,
        "caution" => BlockQuoteKind::Caution,
        _ => return None,
    })
}

/// Replaces the icons of a checklist with checkboxes, because mdBook's icon
/// set doesn't have them.
fn convert_checklists(tree: &mut Tree<Node>) {
    for value in tree.values_mut() {
        let Node::Element(el) = value else { continue };
        if el.name() != "i" {
            continue;
        }
        let checked = has_class(el, "fa-check-square-o");
        if !checked && !has_class(el, "fa-square-o") {
            continue;
        }
        let mut input = Element::new("input");
        input.insert_attr("type", "checkbox".into());
        input.insert_attr("disabled", "".into());
        if checked {
            input.insert_attr("checked", "".into());
        }
        *value = Node::Element(input);
    }
}

/// Wraps the text of listings that don't have a language in `<code>`, which
/// mdBook needs for its styling and the copy button.
fn wrap_listings(tree: &mut Tree<Node>) {
    let pres = find_all(tree, |el| el.name() == "pre" && el.attr("class").is_none());
    for id in pres {
        let node = tree.get(id).unwrap();
        let in_listing = node.ancestors().take(2).any(|n| {
            is_element(n, |el| {
                has_class(el, "listingblock") || has_class(el, "literalblock")
            })
        });
        if !in_listing
            || node
                .children()
                .any(|n| is_element(n, |el| el.name() == "code"))
        {
            continue;
        }
        let code_id = new_element(tree, "code", "");
        let mut code = tree.get_mut(code_id).unwrap();
        code.reparent_from_id_append(id);
        tree.get_mut(id).unwrap().append_id(code_id);
    }
}

/// Wraps tables in a `<div>`, so that wide tables can be scrolled.
fn wrap_tables(tree: &mut Tree<Node>) {
    for id in find_all(tree, |el| {
        el.name() == "table" && has_class(el, "tableblock")
    }) {
        let wrapper_id = new_element(tree, "div", "table-wrapper");
        tree.get_mut(id).unwrap().insert_id_before(wrapper_id);
        tree.get_mut(wrapper_id).unwrap().append_id(id);
    }
}

/// Renames the `content` class, which mdBook uses for the whole page.
fn rename_content_class(el: &mut Element) {
    if has_class(el, "content") {
        let renamed: Vec<_> = classes(el)
            .map(|class| {
                if class == "content" {
                    "adoc-content"
                } else {
                    class
                }
            })
            .collect();
        let renamed = renamed.join(" ");
        el.insert_attr("class", renamed.into());
    }
}

/// Fixes links to a `README.adoc`, which is rendered as `index.html`.
fn fix_readme_link(el: &mut Element) {
    if el.name() != "a" {
        return;
    }
    let Some(href) = el.attr("href") else { return };
    if href.contains(':') {
        return;
    }
    let (path, anchor) = match href.find('#') {
        Some(pos) => href.split_at(pos),
        None => (href, ""),
    };
    let (dir, file) = match path.rfind('/') {
        Some(pos) => path.split_at(pos + 1),
        None => ("", path),
    };
    if file.eq_ignore_ascii_case("readme.html") {
        let href = format!("{dir}index.html{anchor}");
        el.insert_attr("href", href.into());
    }
}

/// Most icons are only available in the "solid" style.
fn use_solid_icon(el: &mut Element) {
    if el.name() == "i" && classes(el).next() == Some("fa") {
        let class = format!("fas{}", &el.attr("class").unwrap()[2..]);
        el.insert_attr("class", class.into());
    }
}

fn is_block_element(name: &str) -> bool {
    matches!(
        name,
        "blockquote" | "details" | "div" | "dl" | "hr" | "ol" | "p" | "pre" | "table" | "ul"
    )
}

pub(super) fn new_element(tree: &mut Tree<Node>, name: &str, class: &str) -> NodeId {
    let mut el = Element::new(name);
    if !class.is_empty() {
        el.insert_attr("class", class.into());
    }
    tree.orphan(Node::Element(el)).id()
}

pub(super) fn find_all(tree: &Tree<Node>, filter: impl Fn(&Element) -> bool) -> Vec<NodeId> {
    tree.root()
        .descendants()
        .filter(|node| is_element(*node, &filter))
        .map(|node| node.id())
        .collect()
}

pub(super) fn is_element(node: NodeRef<'_, Node>, filter: impl Fn(&Element) -> bool) -> bool {
    node.value().as_element().is_some_and(filter)
}

fn classes(el: &Element) -> impl Iterator<Item = &str> {
    el.attr("class").unwrap_or_default().split_whitespace()
}

pub(super) fn has_class(el: &Element, class: &str) -> bool {
    classes(el).any(|c| c == class)
}

pub(super) fn text_of(node: NodeRef<'_, Node>) -> String {
    node.descendants()
        .filter_map(|n| match n.value() {
            Node::Text(text) => Some(&**text),
            _ => None,
        })
        .collect::<String>()
        .trim()
        .to_owned()
}
