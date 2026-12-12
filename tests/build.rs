//! Tests that run the `adocbook` command.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use tempfile::TempDir;

/// Creates a book from `(path, content)` pairs.
fn book(files: &[(&str, &str)]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, content) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    dir
}

fn adocbook(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_adocbook"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

/// Builds the book and returns the log.
fn build(dir: &TempDir) -> String {
    let output = adocbook(dir.path(), &["build"]);
    let log = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "{log}");
    log
}

fn read(dir: &TempDir, path: &str) -> String {
    fs::read_to_string(dir.path().join(path)).unwrap()
}

#[track_caller]
fn assert_contains(text: &str, expected: &str) {
    assert!(
        text.contains(expected),
        "`{expected}` not found in:\n{text}"
    );
}

/// Builds a book with a single chapter and returns the chapter's HTML.
fn render(chapter: &str) -> String {
    let dir = book(&[
        ("src/SUMMARY.md", "- [One](one.adoc)\n"),
        ("src/one.adoc", chapter),
    ]);
    build(&dir);
    let html = read(&dir, "book/one.html");
    let start = html.find("<main>").unwrap();
    let end = html.find("</main>").unwrap();
    html[start..end].to_owned()
}

#[test]
fn headings_have_links() {
    let html = render("= Title\n\n== First Section\n\n== Title\n");
    assert_contains(
        &html,
        r##"<a class="header" href="#first-section">First Section</a>"##,
    );
    // The IDs of the title and the section must be different.
    assert_contains(&html, r#"<h2 id="title">"#);
    assert_contains(&html, r#"<h1 id="title-1">"#);
}

#[test]
fn admonitions() {
    let html = render("= One\n\nNOTE: Some *text*.\n\n.Title\n[WARNING]\n====\nBlock\n====\n");
    assert_contains(
        &html,
        r#"<blockquote class="blockquote-tag blockquote-tag-note">"#,
    );
    assert_contains(&html, "<span>Note</span>");
    assert_contains(&html, "Some <strong>text</strong>.");
    assert_contains(&html, "<span>Warning: Title</span>");
    assert!(!html.contains("admonitionblock"));
    assert!(!html.contains("<table"));
}

#[test]
fn listings() {
    let html =
        render("= One\n\n----\nplain\n----\n\n[source,python]\n----\nx = 1 # <1>\n----\n<1> y\n");
    assert_contains(&html, "<pre><code>plain</code></pre>");
    assert_contains(&html, r#"<code class="language-python""#);
    assert_contains(&html, r#"<i class="conum" data-value="1"></i>"#);
}

#[test]
fn checklists_tables_and_icons() {
    let html = render("= One\n\n* [x] done\n\n|===\n|cell\n|===\n\nicon:heart[]\n");
    assert_contains(&html, r#"<input type="checkbox" disabled="" checked="">"#);
    assert_contains(&html, r#"<div class="table-wrapper">"#);
    assert_contains(&html, "<svg");
}

#[test]
fn links_between_formats() {
    let dir = book(&[
        (
            "src/SUMMARY.md",
            "[Home](README.adoc)\n\n- [A](sub/a.adoc)\n- [M](m.md)\n",
        ),
        (
            "src/README.adoc",
            "= Home\n\nxref:sub/a.adoc#x[a] xref:m.md[m]\n",
        ),
        ("src/sub/a.adoc", "= A\n\nxref:../README.adoc#y[home]\n"),
        ("src/m.md", "# M\n\n[a](sub/a.adoc#x)\n"),
    ]);
    build(&dir);
    let home = read(&dir, "book/index.html");
    assert_contains(&home, r#"<h1 id="home">"#);
    assert_contains(&home, r#"href="sub/a.html#x""#);
    assert_contains(&home, r#"href="m.html""#);
    assert_contains(&read(&dir, "book/sub/a.html"), r#"href="../index.html#y""#);
    assert_contains(&read(&dir, "book/m.html"), r#"href="sub/a.html#x""#);
    // The sources aren't copied.
    assert!(!dir.path().join("book/sub/a.adoc").exists());
}

#[test]
#[cfg(feature = "search")]
fn search_and_print() {
    let dir = book(&[
        ("src/SUMMARY.md", "- [One](one.adoc)\n- [Two](two.adoc)\n"),
        ("src/one.adoc", "= One\n\nxref:two.adoc[]\n\n== Findme\n"),
        ("src/two.adoc", "= Two\n"),
    ]);
    build(&dir);
    let print = read(&dir, "book/print.html");
    assert_contains(&print, r#"<h2 id="findme">"#);
    assert_contains(&print, r##"href="#two""##);
    let index = fs::read_dir(dir.path().join("book"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            let name = path.file_name().unwrap().to_str().unwrap();
            name.starts_with("searchindex")
        })
        .unwrap();
    assert_contains(&fs::read_to_string(index).unwrap(), "one.html#findme");
}

#[test]
fn includes() {
    let dir = book(&[
        ("book/src/SUMMARY.md", "- [One](sub/one.adoc)\n"),
        (
            "book/src/sub/one.adoc",
            "= One\n\ninclude::part.adoc[]\n\ninclude::../../code.txt[tag=a]\n\n\
             include::../../../secret.txt[]\n",
        ),
        ("book/src/sub/part.adoc", "Part\n"),
        ("book/code.txt", "tag::a[]\nTagged\nend::a[]\nUntagged\n"),
        ("secret.txt", "Secret\n"),
    ]);
    let output = adocbook(dir.path(), &["build", "book"]);
    assert!(output.status.success());
    let html = read(&dir, "book/book/sub/one.html");
    assert_contains(&html, "Part");
    assert_contains(&html, "Tagged");
    assert!(!html.contains("Untagged"));
    // Files outside of the book aren't included.
    assert!(!html.contains("<p>Secret"));
    let log = String::from_utf8_lossy(&output.stderr);
    assert_contains(&log, "WARN src/sub/one.adoc:7: include file not found");
}

#[test]
fn attributes() {
    let dir = book(&[
        (
            "book.toml",
            "[asciidoc.attributes]\nhard = \"config\"\nsoft = \"config@\"\nnumber = 7\n\
             flag = true\nnote-caption = \"Hinweis\"\n",
        ),
        ("src/SUMMARY.md", "- [One](one.adoc)\n"),
        (
            "src/one.adoc",
            "= One\n:hard: chapter\n:soft: chapter\n\n{hard}-{soft}-{number}\n\n\
             ifdef::flag,env-adocbook[]\nVisible\nendif::[]\n\nNOTE: x\n",
        ),
    ]);
    build(&dir);
    let html = read(&dir, "book/one.html");
    assert_contains(&html, "config-chapter-7");
    assert_contains(&html, "Visible");
    assert_contains(&html, "<span>Hinweis</span>");
}

#[test]
fn invalid_config() {
    let dir = book(&[
        ("book.toml", "[asciidoc]\nunknown = 1\n"),
        ("src/SUMMARY.md", "- [One](one.adoc)\n"),
        ("src/one.adoc", "= One\n"),
    ]);
    let output = adocbook(dir.path(), &["build"]);
    assert!(!output.status.success());
    assert_contains(
        &String::from_utf8_lossy(&output.stderr),
        "unknown field `unknown`",
    );
}

/// A book in English and German.
const BILINGUAL: &[(&str, &str)] = &[
    (
        "book.toml",
        "[book]\ntitle = \"Book\"\n\n[asciidoc.attributes]\na = 1\nb = 1\n\n\
         [language.de]\ntitle = \"Buch\"\nasciidoc.attributes = { b = 2, note-caption = \"Notiz\" }\n",
    ),
    (
        "src/SUMMARY.md",
        "# Summary\n\n[Home](README.adoc)\n\n# Part\n\n- [One](sub/one.adoc)\n  - [Draft]()\n- [Two](two.md)\n",
    ),
    (
        "src/SUMMARY.de.md",
        "# Inhalt\n\n[Start](README.adoc)\n\n# Teil\n\n- [Eins](sub/one.adoc)\n  - [Entwurf]()\n",
    ),
    ("src/README.adoc", "= Home\n\nxref:sub/one.adoc[One]\n"),
    (
        "src/README.de.adoc",
        "\u{feff}= Start\n\nNOTE: Values {a}-{b}\n\nxref:sub/one.adoc[Eins]\n",
    ),
    ("src/sub/one.adoc", "= One\n\ninclude::../part.txt[]\n"),
    ("src/sub/one.de.adoc", "= Eins\n\ninclude::../part.txt[]\n"),
    ("src/two.md", "# Two\n\nEnglish\n"),
    ("src/part.txt", "Included\n"),
];

#[test]
fn languages() {
    let dir = book(BILINGUAL);
    let log = build(&dir);
    assert_contains(&log, "Chapters that aren't translated to `de`: two.md");

    let home = read(&dir, "book/index.html");
    assert_contains(&home, "<html lang=\"en\"");
    assert_contains(&home, "<title>Home - Book</title>");
    assert_contains(&home, r#"href="de/index.html" hreflang="de""#);
    assert_contains(
        &read(&dir, "book/sub/one.html"),
        r#"href="../de/sub/one.html" hreflang="de""#,
    );
    assert_contains(&read(&dir, "book/print.html"), r#"href="de/print.html""#);

    let home = read(&dir, "book/de/index.html");
    assert_contains(&home, "<html lang=\"de\"");
    assert_contains(&home, "<title>Start - Buch</title>");
    assert_contains(&home, r#"<h1 id="start">"#);
    assert_contains(&home, "<span>Notiz</span>");
    assert_contains(&home, "Values 1-2");
    assert_contains(&home, r#"<a href="sub/one.html">Eins</a>"#);
    assert_contains(&home, r#"href="../index.html" hreflang="en""#);
    let one = read(&dir, "book/de/sub/one.html");
    assert_contains(&one, "Included");
    assert_contains(&one, r#"href="../../sub/one.html" hreflang="en""#);
    assert_contains(&read(&dir, "book/de/print.html"), r#"href="../print.html""#);

    // Names that aren't translated are those of the original.
    let toc = read(&dir, "book/de/toc.html");
    for name in ["Start", "Teil", "Eins", "Entwurf", "Two"] {
        assert_contains(&toc, name);
    }
    assert_contains(&read(&dir, "book/de/two.html"), "English");
    assert!(!dir.path().join("book/README.de.adoc").exists());
}

#[test]
#[cfg(feature = "search")]
fn texts_in_other_languages() {
    let files = [
        (
            "book.toml",
            "[book]\nlanguage = \"de-AT\"\n\n[language.fr]\n",
        ),
        ("src/SUMMARY.md", "- [A](a.adoc)\n- [B](b.md)\n"),
        (
            "src/a.adoc",
            "= A\n\nTIP: x.footnote:[y]\n\n.T\n|===\n|x\n|===\n",
        ),
        ("src/b.md", "# B\n\n> [!TIP]\n> x\n"),
    ];
    let dir = book(&files);
    build(&dir);
    for (path, texts) in [
        (
            "book/a.html",
            &[
                r#"placeholder="Im Buch suchen …""#,
                r#"title="Suchen (`/`)""#,
                r#"title="Nächstes Kapitel""#,
                "Mit <kbd>S</kbd> oder <kbd>/</kbd> im Buch suchen",
                "<span>Tipp</span>",
                r#"title="Fußnote anzeigen""#,
                "Tabelle 1. T",
            ][..],
        ),
        ("book/b.html", &[r#"title="Vorheriges Kapitel""#, "Tipp"]),
        (
            "book/404.html",
            &[
                "<title>Seite nicht gefunden</title>",
                "Seite nicht gefunden (404)",
            ],
        ),
        // Languages without a translation are in English.
        (
            "book/fr/a.html",
            &[
                r#"placeholder="Search this book ...""#,
                "<span>Tip</span>",
                "Table 1. T",
            ],
        ),
        ("book/fr/b.html", &["Tip"]),
    ] {
        let html = read(&dir, path);
        for text in texts {
            assert_contains(&html, text);
        }
    }
    // The scripts get their texts from `toc.js`.
    for (path, expected) in [
        ("book", r#""Copied!":"Kopiert!""#),
        ("book/fr", "window.ui_texts = {};"),
    ] {
        let toc = fs::read_dir(dir.path().join(path))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                name.starts_with("toc-") && name.ends_with(".js")
            })
            .unwrap();
        assert_contains(&fs::read_to_string(toc).unwrap(), expected);
    }
}

#[test]
fn several_languages_and_settings() {
    let dir = book(&[
        (
            "book.toml",
            "[language.de]\n[language.fr]\n\n[output.html]\n\
             site-url = \"/site/\"\nedit-url-template = \"edit/{path}\"\n\n\
             [output.html.search.chapter]\n\"a.adoc\" = { enable = false }\n",
        ),
        ("src/SUMMARY.md", "- [A](a.adoc)\n"),
        ("src/a.adoc", "= A\n"),
        (
            "src/a.fr.adoc",
            "= Fr\n\n{unknown\n\ninclude::missing.adoc[]\n",
        ),
    ]);
    let log = build(&dir);
    assert_contains(&log, "src/a.fr.adoc:5");
    let html = read(&dir, "book/fr/a.html");
    assert_contains(&html, r#"href="../a.html" hreflang="en""#);
    assert_contains(&html, r#"href="../de/a.html" hreflang="de""#);
    assert!(!html.contains(r#"hreflang="fr""#));
    assert_contains(&html, "edit/src/a.fr.adoc");
    assert_contains(
        &read(&dir, "book/fr/404.html"),
        r#"<base href="/site/fr/">"#,
    );
    assert_contains(&read(&dir, "book/404.html"), r#"<base href="/site/">"#);
}

#[test]
fn invalid_languages() {
    for (config, dir_name, error) in [
        (
            "[language.en]\n",
            "src",
            "`en` is already the language of the book",
        ),
        ("[language.\"../x\"]\n", "src", "isn't a language code"),
        ("[language.de]\n", "src/de", "can't exist"),
        (
            "[language.de]\nunknown = 1\n",
            "src",
            "unknown field `unknown`",
        ),
    ] {
        let dir = book(&[
            ("book.toml", config),
            ("src/SUMMARY.md", "- [A](a.adoc)\n"),
            ("src/a.adoc", "= A\n"),
            (&format!("{dir_name}/file.txt"), ""),
        ]);
        let output = adocbook(dir.path(), &["build"]);
        assert!(!output.status.success(), "{config}");
        assert_contains(&String::from_utf8_lossy(&output.stderr), error);
    }
}

#[test]
fn missing_chapters_are_created() {
    let dir = book(&[(
        "src/SUMMARY.md",
        "- [One](one.adoc)\n  - [Two](sub/two.adoc)\n- [Three](three.md)\n",
    )]);
    build(&dir);
    assert_eq!(read(&dir, "src/one.adoc"), "= One\n");
    assert_eq!(read(&dir, "src/sub/two.adoc"), "= Two\n");
    assert_eq!(read(&dir, "src/three.md"), "# Three\n");
}

#[test]
fn init() {
    let dir = tempfile::tempdir().unwrap();
    let args = ["init", "--force", "--theme", "--title", "Test"];
    let output = adocbook(dir.path(), &args);
    assert!(output.status.success());
    assert_eq!(read(&dir, "src/chapter_1.adoc"), "= Chapter 1\n");
    assert!(!dir.path().join("src/chapter_1.md").exists());
    assert_contains(&read(&dir, "theme/index.hbs"), "asciidoc.css");
    build(&dir);
    assert_contains(&read(&dir, "book/chapter_1.html"), r#"<h1 id="chapter-1">"#);
}

#[test]
fn hidden_chapters() {
    let dir = book(&[
        (
            "book.toml",
            "[output.html]\nhidden-chapters = [\"imprint.adoc\", \"./secret.adoc\"]\n\n\
             [language.de]\n",
        ),
        (
            "src/SUMMARY.md",
            "[Imprint](imprint.adoc)\n\n- [One](one.adoc)\n- [Secret](secret.adoc)\n  \
             - [Sub](sub.adoc)\n- [Two](two.adoc)\n",
        ),
        ("src/imprint.adoc", "= Imprint\n\nThe imprint\n"),
        ("src/imprint.de.adoc", "= Impressum\n"),
        ("src/one.adoc", "= One\n\nxref:imprint.adoc[Imprint]\n"),
        ("src/secret.adoc", "= Secret\n"),
        ("src/sub.adoc", "= Sub\n"),
        ("src/two.adoc", "= Two\n"),
    ]);
    build(&dir);

    // The hidden chapters are rendered, but they aren't in the sidebar.
    for toc in ["book/toc.html", "book/de/toc.html"] {
        let toc = read(&dir, toc);
        assert_contains(&toc, r#"href="one.html""#);
        assert_contains(&toc, r#"href="two.html""#);
        for hidden in ["imprint.html", "secret.html", "sub.html"] {
            assert!(!toc.contains(hidden), "{hidden} in {toc}");
        }
    }
    assert_contains(&read(&dir, "book/imprint.html"), "The imprint");
    assert_contains(
        &read(&dir, "book/de/imprint.html"),
        r#"<h1 id="impressum">"#,
    );
    assert_contains(&read(&dir, "book/sub.html"), r#"<h1 id="sub">"#);

    // The arrows skip them, and they don't have any.
    let one = read(&dir, "book/one.html");
    assert!(!one.contains(r#"rel="prev""#));
    assert_contains(&one, r#"rel="next prefetch" href="two.html""#);
    assert_contains(
        &read(&dir, "book/two.html"),
        r#"rel="prev" href="one.html""#,
    );
    let imprint = read(&dir, "book/imprint.html");
    assert!(!imprint.contains(r#"rel="prev""#) && !imprint.contains(r#"rel="next"#));

    // The first page is the first chapter that isn't hidden.
    assert_contains(&read(&dir, "book/index.html"), r#"<h1 id="one">"#);
    assert_contains(&read(&dir, "book/de/index.html"), r#"<h1 id="one">"#);

    // The print page leaves them out and links to them.
    let print = read(&dir, "book/print.html");
    assert_contains(&print, r#"<h1 id="one">"#);
    assert_contains(&print, r#"<a href="imprint.html">Imprint</a>"#);
    for hidden in ["The imprint", r#"id="secret""#, r#"id="sub""#] {
        assert!(!print.contains(hidden), "{hidden} in print.html");
    }
}

#[test]
fn unknown_hidden_chapter() {
    let dir = book(&[
        (
            "book.toml",
            "[output.html]\nhidden-chapters = [\"imprnt.adoc\"]\n",
        ),
        ("src/SUMMARY.md", "- [One](one.adoc)\n"),
        ("src/one.adoc", "= One\n"),
    ]);
    let output = adocbook(dir.path(), &["build"]);
    assert!(!output.status.success());
    assert_contains(
        &String::from_utf8_lossy(&output.stderr),
        "`imprnt.adoc` in `output.html.hidden-chapters` doesn't match any chapter in SUMMARY.md",
    );
}

#[test]
fn hidden_chapters_with_patterns() {
    let dir = book(&[
        (
            "book.toml",
            "[output.html]\nhidden-chapters = [\"./drafts/**\", \"blog/*.adoc\"]\n",
        ),
        (
            "src/SUMMARY.md",
            "- [One](one.adoc)\n- [Draft](drafts/draft.adoc)\n- [Deep](drafts/x/deep.adoc)\n\
             - [Blog](blog.adoc)\n- [Post](blog/post.adoc)\n- [Old](blog/2025/old.adoc)\n",
        ),
        ("src/one.adoc", "= One\n"),
        ("src/drafts/draft.adoc", "= Draft\n"),
        ("src/drafts/x/deep.adoc", "= Deep\n"),
        ("src/blog.adoc", "= Blog\n"),
        ("src/blog/post.adoc", "= Post\n"),
        ("src/blog/2025/old.adoc", "= Old\n"),
    ]);
    build(&dir);
    let toc = read(&dir, "book/toc.html");
    // `**` is any directories, `*` only matches in one directory.
    for visible in ["one.html", "blog.html", "blog/2025/old.html"] {
        assert_contains(&toc, &format!(r#"href="{visible}""#));
    }
    for hidden in ["drafts/draft.html", "drafts/x/deep.html", "blog/post.html"] {
        assert!(!toc.contains(hidden), "{hidden} in {toc}");
        assert!(dir.path().join("book").join(hidden).exists(), "{hidden}");
    }
}

#[test]
fn invalid_hidden_chapter_pattern() {
    let dir = book(&[
        (
            "book.toml",
            "[output.html]\nhidden-chapters = [\"drafts/[\"]\n",
        ),
        ("src/SUMMARY.md", "- [One](one.adoc)\n"),
        ("src/one.adoc", "= One\n"),
    ]);
    let output = adocbook(dir.path(), &["build"]);
    assert!(!output.status.success());
    assert_contains(
        &String::from_utf8_lossy(&output.stderr),
        "`drafts/[` in `output.html.hidden-chapters` isn't a valid pattern",
    );
}
