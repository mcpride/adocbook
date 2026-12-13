use super::helpers;
use super::static_files::StaticFiles;
use crate::html::{AsciidocConfig, ChapterTree, DiagramsConfig, Page};
use crate::html::{build_trees, render_content_collections, render_markdown, serialize};
use crate::locale::Locale;
use crate::theme::Theme;
use crate::utils::ToUrlPath;
use anyhow::{Context, Result, bail};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use handlebars::Handlebars;
use mdbook_core::book::{Book, BookItem, Chapter};
use mdbook_core::config::{BookConfig, Config, HtmlConfig};
use mdbook_core::utils::fs;
use mdbook_renderer::{RenderContext, Renderer};
use serde_json::json;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use tracing::error;
use tracing::{debug, info, trace, warn};

/// The title of the default 404 page.
pub(crate) const NOT_FOUND_TITLE: &str = "Page not found";
/// The content of the default 404 page.
pub(crate) const NOT_FOUND_CONTENT: &str = "# Document not found (404)\n\nThis URL is invalid, sorry. \
    Please use the navigation bar or search to continue.";

/// The HTML renderer for mdBook.
#[derive(Default)]
#[non_exhaustive]
pub struct HtmlHandlebars {
    asciidoc: AsciidocConfig,
    languages: Vec<(String, String)>,
    hidden_chapters: Vec<String>,
    unlisted_chapters: HashSet<PathBuf>,
    front_matter: bool,
    content_collections: bool,
    diagrams: DiagramsConfig,
}

impl HtmlHandlebars {
    /// Returns a new instance of [`HtmlHandlebars`].
    pub fn new() -> Self {
        HtmlHandlebars::default()
    }

    /// Sets the configuration for AsciiDoc chapters.
    pub fn with_asciidoc(mut self, config: AsciidocConfig) -> Self {
        self.asciidoc = config;
        self
    }

    /// Sets the books in other languages that the pages link to.
    ///
    /// They are pairs of the language and the relative URL from the root of
    /// this book to the root of the other book, like `../de/`. The pages of the
    /// books must have the same paths.
    pub fn with_languages(mut self, languages: Vec<(String, String)>) -> Self {
        self.languages = languages;
        self
    }

    /// Sets the chapters that are left out of the navigation, like an imprint.
    ///
    /// They are paths like in `SUMMARY.md`, or patterns like `drafts/**`.
    /// These chapters and their sub-chapters are rendered, but they aren't in
    /// the sidebar or the print page, and the arrows to the previous and next
    /// chapter skip them.
    pub fn with_hidden_chapters(mut self, chapters: Vec<String>) -> Self {
        self.hidden_chapters = chapters;
        self
    }

    /// Sets the source files of the chapters that aren't in `SUMMARY.md`.
    ///
    /// They are left out of the navigation, like the hidden chapters.
    pub fn with_unlisted_chapters(mut self, source_paths: HashSet<PathBuf>) -> Self {
        self.unlisted_chapters = source_paths;
        self
    }

    /// Sets whether Markdown chapters can start with front matter, which isn't
    /// rendered.
    pub fn with_front_matter(mut self, enable: bool) -> Self {
        self.front_matter = enable;
        self
    }

    /// Sets whether to write `content-collections.json`, a list of all chapters
    /// with their metadata, for example to show the latest blog posts.
    ///
    /// The metadata is in the header of AsciiDoc chapters, and in the front
    /// matter of Markdown chapters.
    pub fn with_content_collections(mut self, enable: bool) -> Self {
        self.content_collections = enable;
        self
    }

    /// Sets which code blocks are rendered as diagrams, and how.
    pub fn with_diagrams(mut self, config: DiagramsConfig) -> Self {
        self.diagrams = config;
        self
    }

    /// Returns the links to a page in the other languages.
    fn language_links(&self, page: &Path) -> serde_json::Value {
        let path_to_root = fs::path_to_root(page);
        let page = page.to_url_path();
        self.languages
            .iter()
            .map(|(code, root)| {
                json!({ "code": code, "link": format!("{path_to_root}{root}{page}") })
            })
            .collect()
    }

    fn render_chapter(
        &self,
        chapter_tree: &ChapterTree<'_>,
        prev_ch: Option<&Chapter>,
        next_ch: Option<&Chapter>,
        is_index: bool,
        mut ctx: RenderChapterContext<'_>,
    ) -> Result<()> {
        // FIXME: This should be made DRY-er and rely less on mutable state
        let ch = chapter_tree.chapter;

        let path = ch.path.as_ref().unwrap();
        // "print.html" is used for the print page.
        if path == Path::new("print.md") {
            bail!("{} is reserved for internal use", path.display());
        };

        if let Some(ref edit_url_template) = ctx.html_config.edit_url_template {
            let full_path = ctx.book_config.src.to_str().unwrap_or_default().to_owned()
                + "/"
                + ch.source_path
                    .clone()
                    .unwrap_or_default()
                    .to_str()
                    .unwrap_or_default();

            let edit_url = edit_url_template.replace("{path}", &full_path);
            ctx.data
                .insert("git_repository_edit_url".to_owned(), json!(edit_url));
        }

        let mut content = String::new();
        serialize(&chapter_tree.tree, &mut content);

        let ctx_path = path
            .to_str()
            .with_context(|| "Could not convert path to str")?;
        let filepath = Path::new(&ctx_path).with_extension("html");

        let book_title = ctx
            .data
            .get("book_title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");

        let title = if let Some(title) = ctx.chapter_titles.get(path) {
            title.clone()
        } else if book_title.is_empty() {
            ch.name.clone()
        } else {
            ch.name.clone() + " - " + book_title
        };

        ctx.data.insert("path".to_owned(), json!(path));
        ctx.data.insert("content".to_owned(), json!(content));
        ctx.data.insert("chapter_title".to_owned(), json!(ch.name));
        ctx.data.insert("title".to_owned(), json!(title));
        ctx.data
            .insert("diagrams".to_owned(), json!(chapter_tree.has_diagrams));
        ctx.data
            .insert("mermaid".to_owned(), json!(chapter_tree.has_mermaid));
        ctx.data
            .insert("path_to_root".to_owned(), json!(fs::path_to_root(path)));
        ctx.data
            .insert("languages".to_owned(), self.language_links(&filepath));
        if let Some(ref section) = ch.number {
            ctx.data
                .insert("section".to_owned(), json!(section.to_string()));
        }

        let redirects = collect_redirects_for_path(&filepath, &ctx.html_config.redirect)?;
        if !redirects.is_empty() {
            ctx.data.insert(
                "fragment_map".to_owned(),
                json!(serde_json::to_string(&redirects)?),
            );
        }

        let mut nav = |name: &str, ch: Option<&Chapter>| {
            let Some(ch) = ch else { return };
            let path = ch
                .path
                .as_ref()
                .unwrap()
                .with_extension("html")
                .to_url_path();
            let obj = json!( {
                "title": ch.name,
                "link": path,
            });
            ctx.data.insert(name.to_string(), obj);
        };
        nav("previous", prev_ch);
        nav("next", next_ch);

        // Render the handlebars template with the data
        debug!("Render template");
        let rendered = ctx.handlebars.render("index", &ctx.data)?;

        // Write to file
        let out_path = ctx.destination.join(filepath);
        fs::write(&out_path, rendered)?;

        if is_index {
            ctx.data.insert("path".to_owned(), json!("index.md"));
            ctx.data.insert("path_to_root".to_owned(), json!(""));
            ctx.data.insert("is_index".to_owned(), json!(true));
            ctx.data.insert(
                "languages".to_owned(),
                self.language_links(Path::new("index.html")),
            );
            let rendered_index = ctx.handlebars.render("index", &ctx.data)?;
            debug!("Creating index.html from {}", ctx_path);
            fs::write(ctx.destination.join("index.html"), rendered_index)?;
        }

        Ok(())
    }

    fn render_404(
        &self,
        ctx: &RenderContext,
        html_config: &HtmlConfig,
        src_dir: &Path,
        handlebars: &mut Handlebars<'_>,
        data: &mut serde_json::Map<String, serde_json::Value>,
    ) -> Result<()> {
        let locale = Locale::new(ctx.config.book.language.as_deref().unwrap_or_default());
        let content_404 = if let Some(ref filename) = html_config.input_404 {
            let path = src_dir.join(filename);
            fs::read_to_string(&path).with_context(|| "failed to read the 404 input file")?
        } else {
            // 404 input not explicitly configured try the default file 404.md
            let default_404_location = src_dir.join("404.md");
            if default_404_location.exists() {
                fs::read_to_string(&default_404_location)
                    .with_context(|| "failed to read the 404 input file")?
            } else {
                locale.text(NOT_FOUND_CONTENT).to_string()
            }
        };
        let options = crate::html::HtmlRenderOptions::new(
            Path::new("404.md"),
            html_config,
            ctx.config.rust.edition,
        );
        let html_content_404 = render_markdown(&content_404, &options);

        let mut data_404 = data.clone();
        let base_url = if let Some(site_url) = &html_config.site_url {
            site_url
        } else {
            debug!(
                "HTML 'site-url' parameter not set, defaulting to '/'. Please configure \
                this to ensure the 404 page work correctly, especially if your site is hosted in a \
                subdirectory on the HTTP server."
            );
            "/"
        };
        data_404.insert("base_url".to_owned(), json!(base_url));
        // Set a dummy path to ensure other paths (e.g. in the TOC) are generated correctly
        data_404.insert("path".to_owned(), json!("404.md"));
        data_404.insert("content".to_owned(), json!(html_content_404));

        let mut title = String::from(locale.text(NOT_FOUND_TITLE));
        if let Some(book_title) = &ctx.config.book.title {
            title.push_str(" - ");
            title.push_str(book_title);
        }
        data_404.insert("title".to_owned(), json!(title));
        let rendered = handlebars.render("index", &data_404)?;

        let output_file = ctx.destination.join(html_config.get_404_output_file());
        fs::write(output_file, rendered)?;
        debug!("Creating 404.html ✓");
        Ok(())
    }

    fn render_print_page(
        &self,
        ctx: &RenderContext,
        handlebars: &Handlebars<'_>,
        data: &mut serde_json::Map<String, serde_json::Value>,
        chapter_trees: Vec<ChapterTree<'_>>,
    ) -> Result<String> {
        let has_diagrams = chapter_trees.iter().any(|tree| tree.has_diagrams);
        let has_mermaid = chapter_trees.iter().any(|tree| tree.has_mermaid);
        let print_content = crate::html::render_print_page(chapter_trees);

        if let Some(ref title) = ctx.config.book.title {
            data.insert("title".to_owned(), json!(title));
        } else {
            // Make sure that the Print chapter does not display the title from
            // the last rendered chapter by removing it from its context
            data.remove("title");
        }
        data.insert("is_print".to_owned(), json!(true));
        data.insert("diagrams".to_owned(), json!(has_diagrams));
        data.insert("mermaid".to_owned(), json!(has_mermaid));
        data.insert("path".to_owned(), json!("print.md"));
        data.insert("content".to_owned(), json!(print_content));
        data.insert(
            "path_to_root".to_owned(),
            json!(fs::path_to_root(Path::new("print.md"))),
        );
        data.insert(
            "languages".to_owned(),
            self.language_links(Path::new("print.html")),
        );

        debug!("Render template");
        let rendered = handlebars.render("index", &data)?;
        Ok(rendered)
    }

    fn register_hbs_helpers(
        &self,
        handlebars: &mut Handlebars<'_>,
        html_config: &HtmlConfig,
        locale: Locale,
    ) {
        handlebars.register_helper(
            "toc",
            Box::new(helpers::toc::RenderToc {
                no_section_label: html_config.no_section_label,
            }),
        );
        handlebars.register_helper("fa", Box::new(helpers::fontawesome::fa_helper));
        handlebars.register_helper("t", Box::new(helpers::text::TextHelper { locale }));
    }

    fn emit_redirects(
        &self,
        root: &Path,
        handlebars: &Handlebars<'_>,
        redirects: &HashMap<String, String>,
    ) -> Result<()> {
        if redirects.is_empty() {
            return Ok(());
        }

        debug!("Emitting redirects");
        let redirects = combine_fragment_redirects(redirects);

        for (original, (dest, fragment_map)) in redirects {
            // Note: all paths are relative to the build directory, so the
            // leading slash in an absolute path means nothing (and would mess
            // up `root.join(original)`).
            let original = original.trim_start_matches('/');
            let filename = root.join(original);
            if filename.exists() {
                // This redirect is handled by the in-page fragment mapper.
                continue;
            }
            if dest.is_empty() {
                bail!(
                    "redirect entry for `{original}` only has source paths with `#` fragments\n\
                     There must be an entry without the `#` fragment to determine the default \
                     destination."
                );
            }
            debug!("Redirecting \"{}\" → \"{}\"", original, dest);
            self.emit_redirect(handlebars, &filename, &dest, &fragment_map)?;
        }

        Ok(())
    }

    fn emit_redirect(
        &self,
        handlebars: &Handlebars<'_>,
        original: &Path,
        destination: &str,
        fragment_map: &BTreeMap<String, String>,
    ) -> Result<()> {
        if let Some(parent) = original.parent() {
            fs::create_dir_all(parent)?
        }

        let js_map = serde_json::to_string(fragment_map)?;

        let ctx = json!({
            "fragment_map": js_map,
            "url": destination,
        });
        let rendered = handlebars.render("redirect", &ctx).with_context(|| {
            format!(
                "Unable to create a redirect file at `{}`",
                original.display()
            )
        })?;
        fs::write(original, rendered)?;

        Ok(())
    }
}

impl Renderer for HtmlHandlebars {
    fn name(&self) -> &str {
        "html"
    }

    fn render(&self, ctx: &RenderContext) -> Result<()> {
        self.render_pages(ctx).map(drop)
    }
}

impl HtmlHandlebars {
    /// Renders the book like [`Renderer::render`], and returns the pages of its
    /// chapters.
    pub fn render_pages(&self, ctx: &RenderContext) -> Result<Vec<Page>> {
        let book_config = &ctx.config.book;
        let html_config = ctx.config.html_config().unwrap_or_default();
        let src_dir = ctx.root.join(&ctx.config.book.src);
        let destination = &ctx.destination;
        let book = &ctx.book;
        let build_dir = ctx.root.join(&ctx.config.build.build_dir);

        if destination.exists() {
            fs::remove_dir_content(destination)
                .with_context(|| "Unable to remove stale HTML output")?;
        }

        trace!("render");
        let mut handlebars = Handlebars::new();

        let theme_dir = match html_config.theme {
            Some(ref theme) => {
                let dir = ctx.root.join(theme);
                if !dir.is_dir() {
                    bail!("theme dir {} does not exist", dir.display());
                }
                dir
            }
            None => ctx.root.join("theme"),
        };

        let theme = Theme::new(theme_dir);

        debug!("Register the index handlebars template");
        handlebars.register_template_string("index", String::from_utf8(theme.index.clone())?)?;

        debug!("Register the head handlebars template");
        handlebars.register_partial("head", String::from_utf8(theme.head.clone())?)?;

        debug!("Register the redirect handlebars template");
        handlebars
            .register_template_string("redirect", String::from_utf8(theme.redirect.clone())?)?;

        debug!("Register the header handlebars template");
        handlebars.register_partial("header", String::from_utf8(theme.header.clone())?)?;

        debug!("Register the toc handlebars template");
        handlebars.register_template_string("toc_js", String::from_utf8(theme.toc_js.clone())?)?;
        handlebars
            .register_template_string("toc_html", String::from_utf8(theme.toc_html.clone())?)?;

        debug!("Register handlebars helpers");
        let locale = Locale::new(book_config.language.as_deref().unwrap_or_default());
        self.register_hbs_helpers(&mut handlebars, &html_config, locale);

        let hidden = hidden_paths(book, &self.hidden_chapters, &self.unlisted_chapters)?;
        let is_hidden = |tree: &ChapterTree<'_>| {
            (tree.chapter.path.as_ref()).is_some_and(|path| hidden.contains(path))
        };
        let navigation = without_hidden(book, &hidden);
        let mut data = make_data(&ctx.root, &navigation, &ctx.config, &html_config, &theme)?;
        data.insert(
            "ui_texts".to_owned(),
            json!(serde_json::to_string(locale.texts)?),
        );

        let chapter_trees = build_trees(
            ctx,
            &html_config,
            &self.asciidoc,
            self.front_matter,
            &self.diagrams,
            locale,
            &src_dir,
        );

        fs::create_dir_all(destination)
            .with_context(|| "Unexpected error when constructing destination path")?;

        let mut static_files = StaticFiles::new(&theme, &html_config, &ctx.root)?;
        if chapter_trees.iter().any(|tree| tree.has_diagrams) {
            static_files.add_diagrams();
        }
        if chapter_trees.iter().any(|tree| tree.has_mermaid) {
            static_files.add_pele();
        }

        // Render search index
        #[cfg(feature = "search")]
        {
            let default = mdbook_core::config::Search::default();
            let search = html_config.search.as_ref().unwrap_or(&default);
            if search.enable {
                super::search::create_files(&search, &mut static_files, &chapter_trees)?;
            }
        }

        debug!("Render toc js");
        {
            let rendered_toc = handlebars.render("toc_js", &data)?;
            static_files.add_builtin("toc.js", rendered_toc.as_bytes());
            debug!("Creating toc.js ✓");
        }

        if html_config.hash_files {
            static_files.hash_files()?;
        }

        debug!("Copy static files");
        let resource_helper = static_files
            .write_files(&destination)
            .with_context(|| "Unable to copy across static files")?;

        handlebars.register_helper("resource", Box::new(resource_helper));

        debug!("Render toc html");
        {
            data.insert("is_toc_html".to_owned(), json!(true));
            data.insert("path".to_owned(), json!("toc.html"));
            let rendered_toc = handlebars.render("toc_html", &data)?;
            fs::write(destination.join("toc.html"), rendered_toc)?;
            debug!("Creating toc.html ✓");
            data.remove("path");
            data.remove("is_toc_html");
        }

        fs::write(
            destination.join(".nojekyll"),
            b"This file makes sure that Github Pages doesn't process mdBook's output.\n",
        )?;

        if let Some(cname) = &html_config.cname {
            fs::write(destination.join("CNAME"), format!("{cname}\n"))?;
        }

        let chapter_ctx = || RenderChapterContext {
            handlebars: &handlebars,
            destination: destination.to_path_buf(),
            data: data.clone(),
            book_config: book_config.clone(),
            html_config: html_config.clone(),
            chapter_titles: &ctx.chapter_titles,
        };
        let visible: Vec<_> = chapter_trees
            .iter()
            .filter(|tree| !is_hidden(tree))
            .collect();
        for (i, chapter_tree) in visible.iter().enumerate() {
            let previous = (i != 0).then(|| visible[i - 1].chapter);
            let next = visible.get(i + 1).map(|tree| tree.chapter);
            self.render_chapter(chapter_tree, previous, next, i == 0, chapter_ctx())?;
        }
        // Hidden chapters are outside of the order of the chapters, so they
        // don't have arrows.
        for chapter_tree in chapter_trees.iter().filter(|tree| is_hidden(tree)) {
            self.render_chapter(chapter_tree, None, None, false, chapter_ctx())?;
        }

        // Render 404 page
        if html_config.input_404 != Some("".to_string()) {
            self.render_404(ctx, &html_config, &src_dir, &mut handlebars, &mut data)?;
        }

        let content_collections = (self.content_collections)
            .then(|| render_content_collections(&chapter_trees))
            .transpose()?;
        // A chapter with the name `index` replaces the copy of the first one.
        let start = (chapter_trees.iter())
            .find(|tree| tree.html_path == Path::new("index.html"))
            .or(visible.first().copied())
            .map(|tree| &tree.html_path);
        let pages = (chapter_trees.iter())
            .map(|tree| Page::new(tree, Some(&tree.html_path) == start))
            .collect();

        // Render the print version.
        if html_config.print.enable {
            let chapter_trees = chapter_trees
                .into_iter()
                .filter(|tree| !is_hidden(tree))
                .collect();
            let print_rendered =
                self.render_print_page(ctx, &handlebars, &mut data, chapter_trees)?;

            fs::write(destination.join("print.html"), print_rendered)?;
            debug!("Creating print.html ✓");
        }

        self.emit_redirects(&ctx.destination, &handlebars, &html_config.redirect)
            .context("Unable to emit redirects")?;

        // Copy all remaining files, avoid a recursive copy from/to the book build dir
        fs::copy_files_except_ext(
            &src_dir,
            destination,
            true,
            Some(&build_dir),
            &["md", "adoc", "asciidoc"],
        )?;

        // After the other files, because the source directory can contain a file
        // of mdbook-content-collections with the same name.
        if let Some(content_collections) = content_collections {
            fs::write(
                destination.join("content-collections.json"),
                content_collections,
            )?;
            debug!("Creating content-collections.json ✓");
        }

        info!("HTML book written to `{}`", destination.display());

        Ok(pages)
    }
}

fn make_data(
    root: &Path,
    book: &Book,
    config: &Config,
    html_config: &HtmlConfig,
    theme: &Theme,
) -> Result<serde_json::Map<String, serde_json::Value>> {
    trace!("make_data");

    let mut data = serde_json::Map::new();
    data.insert(
        "language".to_owned(),
        json!(config.book.language.clone().unwrap_or_default()),
    );
    data.insert(
        "text_direction".to_owned(),
        json!(config.book.realized_text_direction()),
    );
    data.insert(
        "book_title".to_owned(),
        json!(config.book.title.clone().unwrap_or_default()),
    );
    data.insert(
        "description".to_owned(),
        json!(config.book.description.clone().unwrap_or_default()),
    );
    if theme.favicon_png.is_some() {
        data.insert("favicon_png".to_owned(), json!("favicon.png"));
    }
    if theme.favicon_svg.is_some() {
        data.insert("favicon_svg".to_owned(), json!("favicon.svg"));
    }
    if let Some(ref live_reload_endpoint) = html_config.live_reload_endpoint {
        data.insert(
            "live_reload_endpoint".to_owned(),
            json!(live_reload_endpoint),
        );
    }

    let default_theme = match html_config.default_theme {
        Some(ref theme) => theme.to_lowercase(),
        None => "light".to_string(),
    };
    data.insert("default_theme".to_owned(), json!(default_theme));

    let preferred_dark_theme = match html_config.preferred_dark_theme {
        Some(ref theme) => theme.to_lowercase(),
        None => "navy".to_string(),
    };
    data.insert(
        "preferred_dark_theme".to_owned(),
        json!(preferred_dark_theme),
    );

    if html_config.mathjax_support {
        data.insert("mathjax_support".to_owned(), json!(true));
    }

    // Add check to see if there is an additional style
    if !html_config.additional_css.is_empty() {
        let mut css = Vec::new();
        for style in &html_config.additional_css {
            match style.strip_prefix(root) {
                Ok(p) => css.push(p.to_str().expect("Could not convert to str")),
                Err(_) => css.push(style.to_str().expect("Could not convert to str")),
            }
        }
        data.insert("additional_css".to_owned(), json!(css));
    }

    // Add check to see if there is an additional script
    if !html_config.additional_js.is_empty() {
        let mut js = Vec::new();
        for script in &html_config.additional_js {
            match script.strip_prefix(root) {
                Ok(p) => js.push(p.to_str().expect("Could not convert to str")),
                Err(_) => js.push(script.to_str().expect("Could not convert to str")),
            }
        }
        data.insert("additional_js".to_owned(), json!(js));
    }

    if html_config.playground.editable && html_config.playground.copy_js {
        data.insert("playground_js".to_owned(), json!(true));
        if html_config.playground.line_numbers {
            data.insert("playground_line_numbers".to_owned(), json!(true));
        }
    }
    if html_config.playground.copyable {
        data.insert("playground_copyable".to_owned(), json!(true));
    }

    data.insert("print_enable".to_owned(), json!(html_config.print.enable));
    data.insert("fold_enable".to_owned(), json!(html_config.fold.enable));
    data.insert("fold_level".to_owned(), json!(html_config.fold.level));
    data.insert(
        "sidebar_header_nav".to_owned(),
        json!(html_config.sidebar_header_nav),
    );

    let search = html_config.search.clone();
    if cfg!(feature = "search") {
        let search = search.unwrap_or_default();
        data.insert("search_enabled".to_owned(), json!(search.enable));
        data.insert(
            "search_js".to_owned(),
            json!(search.enable && search.copy_js),
        );
    } else if search.is_some() {
        warn!("mdBook compiled without search support, ignoring `output.html.search` table");
        warn!(
            "please reinstall with `cargo install mdbook --force --features search`to use the \
             search feature"
        )
    }

    if let Some(ref git_repository_url) = html_config.git_repository_url {
        data.insert("git_repository_url".to_owned(), json!(git_repository_url));
    }

    let git_repository_icon = match html_config.git_repository_icon {
        Some(ref git_repository_icon) => git_repository_icon,
        None => "fab-github",
    };
    let git_repository_icon_class = match git_repository_icon.split('-').next() {
        Some("fa") => "regular",
        Some("fas") => "solid",
        Some("fab") => "brands",
        _ => "regular",
    };
    data.insert("git_repository_icon".to_owned(), json!(git_repository_icon));
    data.insert(
        "git_repository_icon_class".to_owned(),
        json!(git_repository_icon_class),
    );

    let mut chapters = vec![];

    for item in book.iter() {
        // Create the data to inject in the template
        let mut chapter = BTreeMap::new();

        match *item {
            BookItem::PartTitle(ref title) => {
                chapter.insert("part".to_owned(), json!(title));
            }
            BookItem::Chapter(ref ch) => {
                if let Some(ref section) = ch.number {
                    chapter.insert("section".to_owned(), json!(section.to_string()));
                }

                chapter.insert(
                    "has_sub_items".to_owned(),
                    json!((!ch.sub_items.is_empty()).to_string()),
                );

                chapter.insert("name".to_owned(), json!(ch.name));
                if let Some(ref path) = ch.path {
                    let p = path
                        .to_str()
                        .with_context(|| "Could not convert path to str")?;
                    chapter.insert("path".to_owned(), json!(p));
                }
            }
            BookItem::Separator => {
                chapter.insert("spacer".to_owned(), json!("_spacer_"));
            }
        }

        chapters.push(chapter);
    }

    data.insert("chapters".to_owned(), json!(chapters));

    debug!("[*]: JSON constructed");
    Ok(data)
}

/// Parses the paths or patterns in a setting in `[output.html]`.
///
/// The patterns match paths like in `SUMMARY.md`, with `/`: `*` stands for any
/// characters in a directory, `**` for any directories.
pub fn chapter_patterns(patterns: &[String], setting: &str) -> Result<GlobSet> {
    let mut globs = GlobSetBuilder::new();
    for pattern in patterns {
        let glob = GlobBuilder::new(pattern.trim_start_matches("./"))
            .literal_separator(true)
            .build()
            .with_context(|| {
                format!("`{pattern}` in `output.html.{setting}` isn't a valid pattern")
            })?;
        globs.add(glob);
    }
    Ok(globs.build()?)
}

/// Returns the paths of the hidden chapters and of their sub-chapters.
///
/// `hidden_chapters` are paths or patterns, see [`chapter_patterns`].
/// `unlisted_chapters` are the source files of other hidden chapters.
fn hidden_paths(
    book: &Book,
    hidden_chapters: &[String],
    unlisted_chapters: &HashSet<PathBuf>,
) -> Result<HashSet<PathBuf>> {
    fn visit(
        items: &[BookItem],
        parent_hidden: bool,
        unlisted: &HashSet<PathBuf>,
        patterns: &GlobSet,
        found: &mut [bool],
        hidden: &mut HashSet<PathBuf>,
    ) {
        for item in items {
            let BookItem::Chapter(ch) = item else {
                continue;
            };
            let mut is_hidden = parent_hidden
                || (ch.source_path.as_ref()).is_some_and(|path| unlisted.contains(path));
            if let Some(path) = &ch.path {
                // Like in `SUMMARY.md`, with `/`, but without `./`.
                let path_in_summary = (path.components())
                    .filter(|component| *component != Component::CurDir)
                    .map(|component| component.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                for i in patterns.matches(&path_in_summary) {
                    found[i] = true;
                    is_hidden = true;
                }
                if is_hidden {
                    hidden.insert(path.clone());
                }
            }
            visit(&ch.sub_items, is_hidden, unlisted, patterns, found, hidden);
        }
    }

    let patterns = chapter_patterns(hidden_chapters, "hidden-chapters")?;
    let mut found = vec![false; hidden_chapters.len()];
    let mut hidden = HashSet::new();
    visit(
        &book.items,
        false,
        unlisted_chapters,
        &patterns,
        &mut found,
        &mut hidden,
    );
    if let Some(i) = found.iter().position(|found| !found) {
        bail!(
            "`{}` in `output.html.hidden-chapters` doesn't match any chapter in SUMMARY.md",
            hidden_chapters[i]
        );
    }
    Ok(hidden)
}

/// Returns the book without the hidden chapters, for the sidebar.
fn without_hidden(book: &Book, hidden: &HashSet<PathBuf>) -> Book {
    fn retain(items: &mut Vec<BookItem>, hidden: &HashSet<PathBuf>) {
        items.retain(|item| match item {
            BookItem::Chapter(ch) => !(ch.path.as_ref()).is_some_and(|path| hidden.contains(path)),
            _ => true,
        });
        for item in items {
            if let BookItem::Chapter(ch) = item {
                retain(&mut ch.sub_items, hidden);
            }
        }
    }

    let mut book = book.clone();
    retain(&mut book.items, hidden);
    book
}

struct RenderChapterContext<'a> {
    handlebars: &'a Handlebars<'a>,
    destination: PathBuf,
    data: serde_json::Map<String, serde_json::Value>,
    book_config: BookConfig,
    html_config: HtmlConfig,
    chapter_titles: &'a HashMap<PathBuf, String>,
}

/// Redirect mapping.
///
/// The key is the source path (like `foo/bar.html`). The value is a tuple
/// `(destination_path, fragment_map)`. The `destination_path` is the page to
/// redirect to. `fragment_map` is the map of fragments that override the
/// destination. For example, a fragment `#foo` could redirect to any other
/// page or site.
type CombinedRedirects = BTreeMap<String, (String, BTreeMap<String, String>)>;
fn combine_fragment_redirects(redirects: &HashMap<String, String>) -> CombinedRedirects {
    let mut combined: CombinedRedirects = BTreeMap::new();
    // This needs to extract the fragments to generate the fragment map.
    for (original, new) in redirects {
        if let Some((source_path, source_fragment)) = original.rsplit_once('#') {
            let e = combined.entry(source_path.to_string()).or_default();
            if let Some(old) = e.1.insert(format!("#{source_fragment}"), new.clone()) {
                error!(
                    "internal error: found duplicate fragment redirect \
                     {old} for {source_path}#{source_fragment}"
                );
            }
        } else {
            let e = combined.entry(original.to_string()).or_default();
            e.0 = new.clone();
        }
    }
    combined
}

/// Collects fragment redirects for an existing page.
///
/// The returned map has keys like `#foo` and the value is the new destination
/// path or URL.
fn collect_redirects_for_path(
    path: &Path,
    redirects: &HashMap<String, String>,
) -> Result<BTreeMap<String, String>> {
    let path = format!("/{}", path.to_url_path());
    if redirects.contains_key(&path) {
        bail!(
            "redirect found for existing chapter at `{path}`\n\
            Either delete the redirect or remove the chapter."
        );
    }

    let key_prefix = format!("{path}#");
    let map = redirects
        .iter()
        .filter_map(|(source, dest)| {
            source
                .strip_prefix(&key_prefix)
                .map(|fragment| (format!("#{fragment}"), dest.to_string()))
        })
        .collect();
    Ok(map)
}
