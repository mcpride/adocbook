//! Reads the files for `include::` in AsciiDoc.
//!
//! [`asciidoc_html5`] can do this, too. But it looks for the includes in an
//! included file in the wrong directory if the base directory isn't the
//! chapter's directory. Remove this module once a release fixes that:
//! <https://github.com/asciidoc-rs/asciidoc-html5/issues/359>

use asciidoc_parser::Parser;
use asciidoc_parser::attributes::Attrlist;
use asciidoc_parser::parser::{IncludeContent, IncludeFileHandler, IncludeResolution};
use std::path::{Component, Path, PathBuf};

/// The characters 0x80 to 0x9F in Windows-1252. The others are those of Unicode.
const WINDOWS_1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// Reads the files for `include::`.
#[derive(Debug)]
pub(super) struct IncludeHandler {
    /// The book's root directory, as a canonical path.
    pub(super) root: PathBuf,
    /// The directory of the chapter, as a canonical path.
    pub(super) chapter_dir: PathBuf,
    /// Whether files outside of the root may be read.
    pub(super) any_file: bool,
}

impl IncludeHandler {
    /// Returns the path of the `target` of an include in the file `source`.
    fn resolve(&self, source: Option<&str>, target: &str) -> PathBuf {
        let mut dir = self.chapter_dir.clone();
        if let Some(source) = source {
            // The path of the chapter is absolute, and those of included files are
            // relative to the chapter.
            dir.push(source);
            dir.pop();
        }
        resolve_target(&self.root, &dir, target, self.any_file)
    }
}

/// Returns the path of the `target` of an include in the directory `dir`.
///
/// `root` is the canonical path of the book's directory. Unless `any_file` is
/// set, the path doesn't leave it, like in Asciidoctor: absolute paths start at
/// the root, and `..` stops there. Symbolic links can still lead elsewhere, so
/// check the canonical path, too.
pub(super) fn resolve_target(root: &Path, dir: &Path, target: &str, any_file: bool) -> PathBuf {
    let path = dir.join(target);
    if any_file {
        return path;
    }
    let path = path.strip_prefix(root).unwrap_or(Path::new(target));
    let mut resolved = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => resolved.push(name),
            Component::ParentDir => {
                resolved.pop();
            }
            _ => {}
        }
    }
    root.join(resolved)
}

impl IncludeFileHandler for IncludeHandler {
    fn resolve_target<'src>(
        &self,
        source: Option<&str>,
        target: &str,
        attrlist: &Attrlist<'src>,
        _parser: &Parser,
    ) -> IncludeResolution {
        // This follows symbolic links, which may leave the root.
        let Ok(path) = self.resolve(source, target).canonicalize() else {
            return IncludeResolution::NotFound;
        };
        if !path.is_file() || !(self.any_file || path.starts_with(&self.root)) {
            return IncludeResolution::NotFound;
        }
        let Ok(bytes) = std::fs::read(path) else {
            return IncludeResolution::NotReadable;
        };
        let encoding = attrlist.named_attribute("encoding");
        match encoding.map(|encoding| encoding.value().to_ascii_lowercase()) {
            Some(encoding) if is_windows_1252(&encoding) => {
                IncludeResolution::Found(IncludeContent::transcoded(decode_windows_1252(&bytes)))
            }
            _ => match String::from_utf8(bytes) {
                Ok(text) => {
                    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
                    IncludeResolution::Found(IncludeContent::new(text))
                }
                Err(_) => IncludeResolution::NotDecodable,
            },
        }
    }
}

/// Returns whether an encoding is Windows-1252, or ISO 8859-1, which only has
/// control characters where Windows-1252 has additional ones.
fn is_windows_1252(encoding: &str) -> bool {
    matches!(
        encoding,
        "iso-8859-1" | "iso8859-1" | "latin-1" | "latin1" | "windows-1252" | "cp-1252" | "cp1252"
    )
}

fn decode_windows_1252(bytes: &[u8]) -> String {
    (bytes.iter())
        .map(|&byte| match byte {
            0x80..=0x9f => WINDOWS_1252[usize::from(byte - 0x80)],
            _ => char::from(byte),
        })
        .collect()
}
