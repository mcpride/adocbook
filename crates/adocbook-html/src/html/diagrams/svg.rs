//! Prepares SVG to be put into a page.

use mdbook_core::static_regex;
use sha2::{Digest, Sha256};
use std::collections::HashSet;

/// Returns the `<svg>` element of a document, with a prefix for its IDs.
///
/// The IDs would otherwise collide with those of other diagrams, for example on
/// the print page, or with those of the page, like the IDs of headings. The
/// prefix is from a hash of the SVG, so it's the same in every build.
pub(super) fn prepare(svg: &str) -> String {
    // Without an XML declaration, doctype or comments before it.
    let svg = svg.find("<svg").map_or(svg, |start| &svg[start..]);
    let svg = svg.trim_end();

    static_regex!(ID, r#"\bid="([A-Za-z_][\w-]*)""#);
    let ids: HashSet<&str> = ID
        .captures_iter(svg)
        .map(|caps| caps.get(1).unwrap().as_str())
        .collect();
    if ids.is_empty() {
        return svg.to_owned();
    }
    let hash = Sha256::digest(svg.as_bytes());
    let prefix = format!("d{}-", hex::encode(&hash[..4]));

    let svg = ID.replace_all(svg, |caps: &regex::Captures<'_>| {
        format!(r#"id="{prefix}{}""#, &caps[1])
    });
    // References like `url(#a)`, `href="#a"` and selectors like `#a .b`.
    static_regex!(REFERENCE, r"#([A-Za-z_][\w-]*)");
    REFERENCE
        .replace_all(&svg, |caps: &regex::Captures<'_>| {
            if ids.contains(&caps[1]) {
                format!("#{prefix}{}", &caps[1])
            } else {
                caps[0].to_owned()
            }
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::prepare;

    #[test]
    fn ids_get_a_prefix() {
        let svg = "<?xml version=\"1.0\"?>\n<svg><defs><marker id=\"arrow\"/></defs>\
                   <style>#arrow .x { fill: #fff; }</style>\
                   <path id=\"p\" marker-end=\"url(#arrow)\"/><use href=\"#p\"/>\
                   <a href=\"#elsewhere\"/></svg>\n";
        let prepared = prepare(svg);
        let prefix = &prepared[prepared.find("id=\"").unwrap() + 4..][..10];
        assert!(
            prefix.starts_with('d') && prefix.ends_with('-'),
            "{prepared}"
        );
        assert_eq!(
            prepared,
            format!(
                "<svg><defs><marker id=\"{prefix}arrow\"/></defs>\
                 <style>#{prefix}arrow .x {{ fill: #fff; }}</style>\
                 <path id=\"{prefix}p\" marker-end=\"url(#{prefix}arrow)\"/><use href=\"#{prefix}p\"/>\
                 <a href=\"#elsewhere\"/></svg>"
            )
        );
    }

    #[test]
    fn without_ids() {
        assert_eq!(prepare("<svg><rect/></svg>"), "<svg><rect/></svg>");
    }
}
