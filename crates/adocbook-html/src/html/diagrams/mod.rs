//! Diagrams (adocBook).
//!
//! Diagrams are code blocks in the language of the diagram: ```` ```plantuml ````
//! in Markdown, `[source,plantuml]` in AsciiDoc, and also `[plantuml]` like in
//! Asciidoctor Diagram. Each language has a renderer, set in
//! `[output.html.diagrams]`:
//!
//! - `browser`: Mermaid becomes `<pre class="mermaid">` with the source as text,
//!   which [Pele](https://github.com/obsidianmd/pele) renders in the browser.
//!   Pages with these diagrams load Pele, other pages don't.
//! - `native`: PlantUML and Lini are rendered to SVG when the book is built.
//! - `kroki`: A [Kroki](https://kroki.io/) server renders the diagram to SVG
//!   when the book is built. It knows many more languages.
//!
//! The SVG is put into the page. Its IDs get a prefix, so that they don't
//! collide with those of other diagrams or of the page.

#[cfg(feature = "kroki")]
mod kroki;
#[cfg(feature = "lini")]
mod lini;
#[cfg(feature = "plantuml")]
mod plantuml;
mod svg;

use super::asciidoc::{find_all, has_class, is_element, new_element};
use super::includes::resolve_target;
use super::tree::{Element, Node};
use crate::html::IncludeScope;
use crate::utils::ToUrlPath;
use anyhow::{Result, bail};
use asciidoc_html5::Document;
use asciidoc_parser::HasSpan;
use asciidoc_parser::blocks::{BlockSelector, FindBlocks, IsBlock};
use ego_tree::{NodeRef, Tree};
use serde::{Deserialize, Deserializer};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use tracing::warn;

/// The class of a diagram that is rendered in the browser, as expected by Pele
/// and by mdBook preprocessors like `mdbook-pele` and `mdbook-mermaid`.
const BROWSER_CLASS: &str = "mermaid";

/// The Kroki server if `kroki` isn't set.
#[cfg(feature = "kroki")]
const DEFAULT_KROKI: &str = "https://kroki.io";

/// Other names of languages, like `puml` for `plantuml`.
const ALIASES: [(&str, &str); 2] = [("puml", "plantuml"), ("dot", "graphviz")];

/// The `[output.html.diagrams]` table in `book.toml`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct DiagramsConfig {
    /// The address of the Kroki server, by default `https://kroki.io`.
    pub kroki: Option<String>,
    /// The setting for each language, like `plantuml = "kroki"`.
    #[serde(flatten)]
    pub languages: BTreeMap<String, DiagramSetting>,
}

/// The setting for a diagram language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DiagramSetting {
    /// `false`: The code isn't a diagram.
    Off,
    /// `true`: The default renderer of the language, else Kroki.
    Default,
    /// The name of a renderer.
    Renderer(DiagramRenderer),
}

/// What renders a diagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DiagramRenderer {
    /// Pele in the browser, for Mermaid.
    Browser,
    /// A library in adocBook, for PlantUML and Lini.
    Native,
    /// A Kroki server, when the book is built.
    Kroki,
}

impl<'de> Deserialize<'de> for DiagramSetting {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Flag(bool),
            Name(String),
        }
        match Raw::deserialize(deserializer)? {
            Raw::Flag(false) => Ok(DiagramSetting::Off),
            Raw::Flag(true) => Ok(DiagramSetting::Default),
            Raw::Name(name) => match name.as_str() {
                "browser" => Ok(DiagramSetting::Renderer(DiagramRenderer::Browser)),
                "native" => Ok(DiagramSetting::Renderer(DiagramRenderer::Native)),
                "kroki" => Ok(DiagramSetting::Renderer(DiagramRenderer::Kroki)),
                _ => Err(serde::de::Error::custom(format!(
                    "`{name}` isn't a renderer: \"browser\", \"native\", \"kroki\", true or false"
                ))),
            },
        }
    }
}

impl DiagramsConfig {
    /// Checks that the renderers can render their languages.
    pub fn check(&self) -> Result<()> {
        for (language, setting) in &self.languages {
            if canonical(language) != language {
                bail!(
                    "`{language}` in `output.html.diagrams` is another name for `{}`, use that",
                    canonical(language)
                );
            }
            let DiagramSetting::Renderer(renderer) = setting else {
                continue;
            };
            match renderer {
                DiagramRenderer::Browser if language != "mermaid" => {
                    bail!("only Mermaid diagrams can be rendered by the browser, not `{language}`")
                }
                DiagramRenderer::Native if !matches!(language.as_str(), "plantuml" | "lini") => {
                    bail!(
                        "only PlantUML and Lini diagrams can be rendered by adocBook, not \
                         `{language}`, use \"kroki\""
                    )
                }
                DiagramRenderer::Native if native_renderer(language).is_none() => {
                    bail!("adocBook was built without the `{language}` feature")
                }
                DiagramRenderer::Kroki if !cfg!(feature = "kroki") => {
                    bail!("adocBook was built without the `kroki` feature")
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Returns the renderer of a language, if it's a diagram.
    fn renderer(&self, language: &str) -> Option<DiagramRenderer> {
        let language = canonical(language);
        let default = || match language {
            "mermaid" => Some(DiagramRenderer::Browser),
            _ => native_renderer(language),
        };
        match self.languages.get(language) {
            Some(DiagramSetting::Off) => None,
            Some(DiagramSetting::Default) => default().or(Some(DiagramRenderer::Kroki)),
            Some(DiagramSetting::Renderer(renderer)) => Some(*renderer),
            None => default(),
        }
    }

    /// Returns the languages of diagrams, with their other names.
    fn languages(&self) -> HashSet<&str> {
        let mut languages: HashSet<&str> = ["mermaid", "plantuml", "lini"].into();
        languages.extend(self.languages.keys().map(String::as_str));
        for (alias, language) in ALIASES {
            if languages.contains(language) {
                languages.insert(alias);
            }
        }
        languages.retain(|language| self.renderer(language).is_some());
        languages
    }

    #[cfg(feature = "kroki")]
    fn kroki_server(&self) -> &str {
        self.kroki
            .as_deref()
            .unwrap_or(DEFAULT_KROKI)
            .trim_end_matches('/')
    }
}

/// Returns the usual name of a language.
fn canonical(language: &str) -> &str {
    ALIASES
        .iter()
        .find(|(alias, _)| *alias == language)
        .map_or(language, |(_, language)| language)
}

/// Returns [`DiagramRenderer::Native`] if adocBook can render the language.
fn native_renderer(language: &str) -> Option<DiagramRenderer> {
    let native = match language {
        "plantuml" => cfg!(feature = "plantuml"),
        "lini" => cfg!(feature = "lini"),
        _ => false,
    };
    native.then_some(DiagramRenderer::Native)
}

/// What a chapter needs to render its diagrams.
pub(crate) struct DiagramContext<'a> {
    pub(crate) config: &'a DiagramsConfig,
    /// The chapter's source file, for messages.
    pub(crate) source_path: &'a Path,
    /// Where PlantUML's `!include` reads files.
    #[cfg_attr(
        not(feature = "plantuml"),
        allow(dead_code, reason = "only for PlantUML")
    )]
    pub(crate) includes: Includes,
}

/// Where diagrams can include files from, like `include::` in AsciiDoc.
#[derive(Debug, Clone)]
pub(crate) struct Includes {
    /// The canonical path of the book's directory.
    pub(crate) root: PathBuf,
    /// The canonical path of the chapter's directory.
    pub(crate) chapter_dir: PathBuf,
    pub(crate) scope: IncludeScope,
}

impl Includes {
    /// Returns the file of an include in `dir`, or the chapter's directory, if
    /// it may be read.
    #[cfg_attr(
        not(feature = "plantuml"),
        allow(dead_code, reason = "only for PlantUML")
    )]
    pub(crate) fn resolve(&self, dir: Option<&Path>, target: &str) -> Option<PathBuf> {
        let any_file = match self.scope {
            IncludeScope::Secure => return None,
            IncludeScope::Safe => false,
            IncludeScope::Unsafe => true,
        };
        let dir = dir.unwrap_or(&self.chapter_dir);
        let path = resolve_target(&self.root, dir, target, any_file)
            .canonicalize()
            .ok()?;
        (path.is_file() && (any_file || path.starts_with(&self.root))).then_some(path)
    }
}

/// The diagrams in a chapter.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Found {
    /// Whether there are diagrams, which need the stylesheet.
    pub(crate) any: bool,
    /// Whether there are diagrams for the browser, which need Pele.
    pub(crate) browser: bool,
}

/// Converts the code blocks in the languages of diagrams to diagrams.
pub(crate) fn convert_code_blocks(tree: &mut Tree<Node>, ctx: &DiagramContext<'_>) -> Found {
    let mut found = Found::default();
    let codes = find_all(tree, |el| el.name() == "code" && language(el).is_some());
    for code_id in codes {
        let code = tree.get(code_id).unwrap();
        let language = language(code.value().as_element().unwrap()).unwrap();
        let Some(renderer) = ctx.config.renderer(&language) else {
            continue;
        };
        let Some(pre) = code
            .parent()
            .filter(|n| is_element(*n, |el| el.name() == "pre"))
        else {
            continue;
        };
        let pre_id = pre.id();
        let source = raw_text(code);

        if renderer == DiagramRenderer::Browser {
            let mut pre = tree.get_mut(pre_id).unwrap();
            while let Some(mut child) = pre.first_child() {
                child.detach();
            }
            pre.append(Node::Text(source.into()));
            let Node::Element(el) = pre.value() else {
                unreachable!()
            };
            el.insert_attr("class", BROWSER_CLASS.into());
            found.browser = true;
            found.any = true;
            continue;
        }

        let svg = match render(renderer, canonical(&language), &source, ctx) {
            Ok(svg) => svg,
            Err(message) => {
                warn!(
                    "{}: the {language} diagram can't be rendered: {message}",
                    ctx.source_path.to_url_path()
                );
                continue;
            }
        };
        let class = format!("diagram diagram-{}", canonical(&language));
        let div_id = new_element(tree, "div", &class);
        let mut div = tree.get_mut(div_id).unwrap();
        div.append(Node::RawData(svg::prepare(&svg).into()));
        tree.get_mut(pre_id).unwrap().insert_id_before(div_id);
        tree.get_mut(pre_id).unwrap().detach();
        found.any = true;
    }
    found
}

/// Renders a diagram to SVG when the book is built.
fn render(
    renderer: DiagramRenderer,
    language: &str,
    source: &str,
    ctx: &DiagramContext<'_>,
) -> Result<String, String> {
    let _ = (source, ctx);
    match (renderer, language) {
        #[cfg(feature = "plantuml")]
        (DiagramRenderer::Native, "plantuml") => plantuml::render(source, &ctx.includes),
        #[cfg(feature = "lini")]
        (DiagramRenderer::Native, "lini") => lini::render(source),
        #[cfg(feature = "kroki")]
        (DiagramRenderer::Kroki, _) => kroki::render(ctx.config.kroki_server(), language, source),
        _ => Err(format!("adocBook was built without {language} diagrams")),
    }
}

/// Returns the language of a code block, from its class `language-…`.
fn language(el: &Element) -> Option<String> {
    let class = el.attr("class")?;
    class
        .split_whitespace()
        .find_map(|class| class.strip_prefix("language-"))
        .map(str::to_owned)
}

/// Returns whether an element is a diagram, whose source isn't text for the
/// search index.
#[cfg(feature = "search")]
pub(crate) fn is_diagram(el: &Element) -> bool {
    el.name() == "pre" && has_class(el, BROWSER_CLASS)
}

/// Returns the languages of the AsciiDoc blocks with the style of a diagram,
/// like `[plantuml]`, by their lines.
///
/// Asciidoctor's HTML doesn't keep the style of a listing, so the lines are
/// used to find these blocks again by their `data-source-line`. Only delimited
/// listing and literal blocks are diagrams, because the text of a paragraph is
/// changed by substitutions, like `->` to an arrow.
pub(crate) fn asciidoc_diagram_lines(
    document: &Document<'_>,
    config: &DiagramsConfig,
) -> HashMap<usize, String> {
    let languages = config.languages();
    let selector = BlockSelector::new().traverse_documents(true);
    document
        .find_blocks(&selector)
        .filter(|block| matches!(block.resolved_context().as_ref(), "listing" | "literal"))
        .filter_map(|block| {
            let style = block.resolved_style()?;
            languages
                .contains(style)
                .then(|| (block.span().line(), style.to_owned()))
        })
        .collect()
}

/// Marks the AsciiDoc blocks in `lines` as code blocks in their languages, and
/// removes the `data-source-line` attributes that were only added to find them.
pub(crate) fn mark_asciidoc_diagrams(tree: &mut Tree<Node>, lines: &HashMap<usize, String>) {
    let mut blocks = Vec::new();
    for node in tree.root().descendants() {
        let Some(el) = node.value().as_element() else {
            continue;
        };
        let Some(language) = (el.attr("data-source-line"))
            .and_then(|line| line.parse().ok())
            .and_then(|line: usize| lines.get(&line))
        else {
            continue;
        };
        if has_class(el, "listingblock") || has_class(el, "literalblock") {
            blocks.push((node.id(), language));
        }
    }
    for (block_id, language) in blocks {
        let block = tree.get(block_id).unwrap();
        let Some(pre_id) = block
            .descendants()
            .find(|n| is_element(*n, |el| el.name() == "pre"))
            .map(|n| n.id())
        else {
            continue;
        };
        let code_id = new_element(tree, "code", &format!("language-{language}"));
        let mut code = tree.get_mut(code_id).unwrap();
        code.reparent_from_id_append(pre_id);
        tree.get_mut(pre_id).unwrap().append_id(code_id);
    }
    for value in tree.values_mut() {
        if let Node::Element(el) = value {
            el.remove_attr("data-source-line");
        }
    }
}

/// Returns the text of a node, without trimming it like
/// [`text_of`](super::asciidoc::text_of).
fn raw_text(node: NodeRef<'_, Node>) -> String {
    node.descendants()
        .filter_map(|n| match n.value() {
            Node::Text(text) => Some(&**text),
            _ => None,
        })
        .collect()
}
