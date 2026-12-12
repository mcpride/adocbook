//! Chapters that don't have to be in `SUMMARY.md`.
//!
//! `auto-chapters` in `[output.html]` has patterns for files that are added to
//! the book, like blog posts. They aren't in the navigation.

use crate::language::HtmlRenderer;
use adocbook_html::{ChapterInfo, chapter_patterns};
use anyhow::{Context, Result};
use mdbook_core::book::Chapter;
use mdbook_core::utils::fs;
use mdbook_driver::MDBook;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tracing::{info, warn};
use walkdir::WalkDir;

/// Returns the chapters that match `patterns` and aren't in `SUMMARY.md`.
pub fn find(book: &MDBook, patterns: &[String], renderer: &HtmlRenderer) -> Result<Vec<Chapter>> {
    if patterns.is_empty() {
        return Ok(Vec::new());
    }
    let globs = chapter_patterns(patterns, "auto-chapters")?;
    let mut found = vec![false; patterns.len()];
    let src_dir = book.source_dir();
    let listed: HashSet<PathBuf> = (book.book.chapters())
        .filter_map(|chapter| chapter.source_path.as_ref())
        .filter_map(|path| src_dir.join(path).canonicalize().ok())
        .collect();

    let mut chapters = Vec::new();
    let mut drafts = Vec::new();
    let files = WalkDir::new(&src_dir)
        .follow_links(true)
        .sort_by_file_name()
        .into_iter()
        // Like in other tools, these are only parts of other files.
        .filter_entry(|entry| {
            entry.depth() == 0 || !entry.file_name().to_string_lossy().starts_with('_')
        });
    for entry in files {
        let entry = entry?;
        let file = entry.path();
        let extension = file.extension().unwrap_or_default();
        if !entry.file_type().is_file()
            || !["adoc", "asciidoc", "md"]
                .iter()
                .any(|ext| extension == *ext)
        {
            continue;
        }
        // Like in `SUMMARY.md`, with `/`
        let path = (file.strip_prefix(&src_dir)?.components())
            .map(|component| component.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let matches = globs.matches(&path);
        if matches.is_empty() || path == "SUMMARY.md" {
            continue;
        }
        if let Some(original) = original_of(file, renderer) {
            if !original.exists() {
                warn!(
                    "{path} is left out, because it's a translation, and the original `{}` \
                     doesn't exist",
                    original.file_name().unwrap_or_default().display()
                );
            }
            continue;
        }
        for i in matches {
            found[i] = true;
        }
        if listed.contains(&file.canonicalize()?) {
            continue;
        }
        let content = read(file)?;
        let path = PathBuf::from(path);
        let info = ChapterInfo::read(&content, &path, &book.root, &src_dir, &renderer.asciidoc)
            .with_context(|| format!("Unable to add `{}`", path.display()))?;
        if info.draft && !renderer.show_drafts {
            drafts.push(path.display().to_string());
            continue;
        }
        let name = (info.title)
            .unwrap_or_else(|| file.file_stem().unwrap_or_default().display().to_string());
        chapters.push(Chapter::new(&name, content, path, Vec::new()));
    }

    for (pattern, _) in patterns.iter().zip(found).filter(|(_, found)| !found) {
        warn!("`{pattern}` in `output.html.auto-chapters` doesn't match any file");
    }
    if !drafts.is_empty() {
        info!("Drafts that are left out: {}", drafts.join(", "));
    }
    Ok(chapters)
}

/// Reads a chapter without the byte order mark.
pub fn read(path: &Path) -> Result<String> {
    let content = fs::read_to_string(path)?;
    Ok(content.trim_start_matches('\u{feff}').to_owned())
}

/// Returns the original if a file is a translation, like `post.adoc` for
/// `post.de.adoc`.
fn original_of(file: &Path, renderer: &HtmlRenderer) -> Option<PathBuf> {
    let name = Path::new(file.file_stem()?);
    let code = name.extension()?.to_str()?;
    let is_translation = renderer.languages.contains_key(code);
    is_translation.then(|| {
        let mut original = name.file_stem().unwrap_or_default().to_owned();
        original.push(".");
        original.push(file.extension().unwrap_or_default());
        file.with_file_name(original)
    })
}
