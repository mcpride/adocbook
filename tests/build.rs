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
