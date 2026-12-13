//! Mermaid diagrams (adocBook).
//!
//! Diagrams are code blocks in the language `mermaid`: ```` ```mermaid ```` in
//! Markdown, `[source,mermaid]` in AsciiDoc, and also `[mermaid]` like in
//! Asciidoctor Diagram. They become `<pre class="mermaid">` with the source as
//! text, which [Pele](https://github.com/obsidianmd/pele) renders to SVG in the
//! browser. Pages with diagrams load Pele, other pages don't.

use super::asciidoc::{find_all, has_class, is_element, new_element};
use super::tree::{Element, Node};
use asciidoc_html5::Document;
use asciidoc_parser::HasSpan;
use asciidoc_parser::blocks::{BlockSelector, FindBlocks, IsBlock};
use ego_tree::Tree;
use std::collections::HashSet;

/// The class of a code block with a Mermaid diagram.
const LANGUAGE_CLASS: &str = "language-mermaid";

/// The class of a diagram, as expected by Pele and by mdBook preprocessors like
/// `mdbook-pele` and `mdbook-mermaid`.
const DIAGRAM_CLASS: &str = "mermaid";

/// Converts the code blocks in the language `mermaid` to diagrams, and returns
/// whether there are any.
pub(crate) fn convert_code_blocks(tree: &mut Tree<Node>) -> bool {
    let codes = find_all(tree, |el| {
        el.name() == "code" && has_class(el, LANGUAGE_CLASS)
    });
    let mut found = false;
    for code_id in codes {
        let code = tree.get(code_id).unwrap();
        let Some(pre) = code
            .parent()
            .filter(|n| is_element(*n, |el| el.name() == "pre"))
        else {
            continue;
        };
        let pre_id = pre.id();
        let source = raw_text(code);

        let mut pre = tree.get_mut(pre_id).unwrap();
        while let Some(mut child) = pre.first_child() {
            child.detach();
        }
        pre.append(Node::Text(source.into()));
        let Node::Element(el) = pre.value() else {
            unreachable!()
        };
        el.insert_attr("class", DIAGRAM_CLASS.into());
        found = true;
    }
    found
}

/// Returns whether an element is a diagram, whose source isn't text for the
/// search index.
pub(crate) fn is_diagram(el: &Element) -> bool {
    el.name() == "pre" && has_class(el, DIAGRAM_CLASS)
}

/// Returns the lines of the AsciiDoc blocks with the style `mermaid`.
///
/// Asciidoctor's HTML doesn't keep the style of a listing, so the lines are
/// used to find these blocks again by their `data-source-line`. Only delimited
/// listing and literal blocks are diagrams, because the text of a paragraph is
/// changed by substitutions, like `->` to an arrow.
pub(super) fn asciidoc_diagram_lines(document: &Document<'_>) -> HashSet<usize> {
    let selector = BlockSelector::new()
        .style(DIAGRAM_CLASS)
        .traverse_documents(true);
    document
        .find_blocks(&selector)
        .filter(|block| matches!(block.resolved_context().as_ref(), "listing" | "literal"))
        .map(|block| block.span().line())
        .collect()
}

/// Marks the AsciiDoc blocks in `lines` as code blocks in the language
/// `mermaid`, and removes the `data-source-line` attributes that were only
/// added to find them.
pub(super) fn mark_asciidoc_diagrams(tree: &mut Tree<Node>, lines: &HashSet<usize>) {
    let mut blocks = Vec::new();
    for node in tree.root().descendants() {
        let Some(el) = node.value().as_element() else {
            continue;
        };
        let Some(line) = el.attr("data-source-line") else {
            continue;
        };
        if line.parse().is_ok_and(|line: usize| lines.contains(&line))
            && (has_class(el, "listingblock") || has_class(el, "literalblock"))
        {
            blocks.push(node.id());
        }
    }
    for value in tree.values_mut() {
        if let Node::Element(el) = value {
            el.remove_attr("data-source-line");
        }
    }

    for block_id in blocks {
        let block = tree.get(block_id).unwrap();
        let Some(pre_id) = block
            .descendants()
            .find(|n| is_element(*n, |el| el.name() == "pre"))
            .map(|n| n.id())
        else {
            continue;
        };
        let code_id = new_element(tree, "code", LANGUAGE_CLASS);
        let mut code = tree.get_mut(code_id).unwrap();
        code.reparent_from_id_append(pre_id);
        tree.get_mut(pre_id).unwrap().append_id(code_id);
    }
}

/// Returns the text of a node, without trimming it like
/// [`text_of`](super::asciidoc::text_of).
fn raw_text(node: ego_tree::NodeRef<'_, Node>) -> String {
    node.descendants()
        .filter_map(|n| match n.value() {
            Node::Text(text) => Some(&**text),
            _ => None,
        })
        .collect()
}
