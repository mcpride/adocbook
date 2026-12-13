//! Tests that run the `adocbook` command.

use serde_json::{Value, json};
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
    assert_contains(&search_index(&dir, "book"), "one.html#findme");
}

#[cfg(feature = "search")]
fn search_index(dir: &TempDir, path: &str) -> String {
    let index = fs::read_dir(dir.path().join(path))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            let name = path.file_name().unwrap().to_str().unwrap();
            name.starts_with("searchindex")
        })
        .unwrap();
    fs::read_to_string(index).unwrap()
}

/// Returns whether the book has a file that starts with `prefix`, like
/// `pele-0b0a46c5.js`.
fn has_file(dir: &TempDir, prefix: &str) -> bool {
    fs::read_dir(dir.path().join("book"))
        .unwrap()
        .any(|entry| (entry.unwrap().file_name().to_str().unwrap()).starts_with(prefix))
}

#[test]
fn mermaid_diagrams() {
    let dir = book(&[
        (
            "src/SUMMARY.md",
            "- [Md](md.md)\n- [Adoc](adoc.adoc)\n- [None](none.adoc)\n",
        ),
        (
            "src/md.md",
            "# Md\n\n```mermaid\ngraph LR\n  A --> B[<b>&</b>]\n```\n",
        ),
        (
            "src/adoc.adoc",
            "= Adoc\n\n[source,mermaid]\n----\ngraph LR\n  C --> D\n----\n\n\
             .Title\n[mermaid]\n----\ngraph TD\n  E --> F\n----\n\n\
             [mermaid,format=svg]\n....\npie\n  \"G\" : 1\n....\n\n\
             |===\na|\n[mermaid]\n----\ngraph TD; H --> I\n----\n|===\n\n\
             ----\nplain\n----\n",
        ),
        (
            "src/none.adoc",
            "= None\n\n[source,rust]\n----\nfn main() {}\n----\n",
        ),
    ]);
    build(&dir);
    let md = read(&dir, "book/md.html");
    assert_contains(
        &md,
        "<pre class=\"mermaid\">graph LR\n  A --&gt; B[&lt;b&gt;&amp;&lt;/b&gt;]\n</pre>",
    );
    assert_contains(&md, "<script src=\"pele-");

    let adoc = read(&dir, "book/adoc.html");
    assert_contains(&adoc, "<pre class=\"mermaid\">graph LR\n  C --&gt; D</pre>");
    assert_contains(&adoc, "<div class=\"title\">Title</div>");
    assert_contains(&adoc, "<pre class=\"mermaid\">graph TD\n  E --&gt; F</pre>");
    assert_contains(&adoc, "<pre class=\"mermaid\">pie\n  \"G\" : 1</pre>");
    assert_contains(&adoc, "<pre class=\"mermaid\">graph TD; H --&gt; I</pre>");
    assert_contains(&adoc, "<pre><code>plain</code></pre>");
    assert!(!adoc.contains("data-source-line"));
    assert!(!adoc.contains("language-mermaid"));

    // Pele is only loaded where it's needed.
    let none = read(&dir, "book/none.html");
    assert!(!none.contains("pele"));
    assert!(!none.contains("mermaid"));
    assert_contains(&read(&dir, "book/print.html"), "<script src=\"pele-");
    assert!(has_file(&dir, "pele-"));
    assert!(has_file(&dir, "mermaid-"));

    // Without diagrams, Pele isn't in the book.
    let dir = book(&[
        ("src/SUMMARY.md", "- [None](none.adoc)\n"),
        ("src/none.adoc", "= None\n"),
    ]);
    build(&dir);
    assert!(!has_file(&dir, "pele-"));
}

#[test]
#[cfg(feature = "search")]
fn mermaid_diagrams_are_not_searched() {
    let dir = book(&[
        ("src/SUMMARY.md", "- [One](one.adoc)\n"),
        (
            "src/one.adoc",
            "= One\n\nfindme\n\n[mermaid]\n----\ngraph LR\n  Hidden --> X\n----\n",
        ),
    ]);
    build(&dir);
    let index = search_index(&dir, "book");
    assert_contains(&index, "findme");
    assert!(!index.contains("hidden"), "{index}");
}

#[test]
fn mermaid_can_be_turned_off() {
    let dir = book(&[
        ("book.toml", "[output.html.diagrams]\nmermaid = false\n"),
        ("src/SUMMARY.md", "- [Md](md.md)\n"),
        (
            "src/md.md",
            "# Md\n\n```mermaid\ngraph LR\n  A --> B\n```\n",
        ),
    ]);
    build(&dir);
    let md = read(&dir, "book/md.html");
    assert_contains(&md, "<code class=\"language-mermaid\">");
    assert!(!md.contains("pele"));
    assert!(!has_file(&dir, "pele-"));
}

#[test]
#[cfg(feature = "plantuml")]
fn plantuml_diagrams() {
    let dir = book(&[
        ("src/SUMMARY.md", "- [Adoc](sub/adoc.adoc)\n- [Md](md.md)\n"),
        (
            "src/inc/people.iuml",
            "!include more/x.iuml\nCarol -> Dave: included\n",
        ),
        ("src/inc/more/x.iuml", "Eve -> Frank: nested\n"),
        (
            "src/sub/adoc.adoc",
            "= Adoc\n\n.Title\n[plantuml]\n----\n@startuml\n!include ../inc/people.iuml\n\
             Alice -> Bob: hi\n@enduml\n----\n\n\
             [source,plantuml]\n----\nclass A\n----\n\n\
             [plantuml]\n----\n???\n----\n",
        ),
        ("src/md.md", "# Md\n\n```puml\nBob -> Alice: back\n```\n"),
    ]);
    let log = build(&dir);
    let adoc = read(&dir, "book/sub/adoc.html");
    assert_contains(&adoc, "<div class=\"title\">Title</div>");
    assert_contains(&adoc, "<div class=\"diagram diagram-plantuml\"><svg");
    for text in [
        ">Alice<",
        ">Carol<",
        ">included<",
        ">Eve<",
        ">nested<",
        ">A<",
    ] {
        assert_contains(&adoc, text);
    }
    assert_contains(
        &log,
        "sub/adoc.adoc: the plantuml diagram can't be rendered",
    );
    // A diagram with an error stays code.
    assert_contains(
        &adoc,
        "<pre><code class=\"language-plantuml\">???</code></pre>",
    );
    // The lines were only needed to find the blocks.
    assert!(!adoc.contains("<div class=\"listingblock\" data-source-line"));

    let md = read(&dir, "book/md.html");
    assert_contains(&md, "<div class=\"diagram diagram-plantuml\"><svg");
    assert_contains(&md, ">back<");
    assert_contains(&md, "<link rel=\"stylesheet\" href=\"css/diagrams-");
    // Pele is only for Mermaid.
    assert!(!md.contains("pele"));
    assert!(!has_file(&dir, "pele-"));
}

#[test]
#[cfg(feature = "plantuml")]
fn plantuml_includes_outside_of_the_book() {
    let dir = book(&[
        ("book/src/SUMMARY.md", "- [One](sub/one.adoc)\n"),
        (
            "book/src/sub/one.adoc",
            "= One\n\n[plantuml]\n----\n!include ../../../secret.iuml\nA -> B\n----\n",
        ),
        ("secret.iuml", "Mallory -> Bob: secret\n"),
    ]);
    let output = adocbook(dir.path(), &["build", "book"]);
    assert!(output.status.success());
    let log = String::from_utf8_lossy(&output.stderr);
    assert_contains(&log, "the plantuml diagram can't be rendered");
    assert!(!read(&dir, "book/book/sub/one.html").contains("Mallory"));

    fs::write(
        dir.path().join("book/book.toml"),
        "[asciidoc]\nsafe-mode = \"unsafe\"\n",
    )
    .unwrap();
    assert!(adocbook(dir.path(), &["build", "book"]).status.success());
    assert_contains(&read(&dir, "book/book/sub/one.html"), ">Mallory<");
}

#[test]
#[cfg(feature = "lini")]
fn lini_diagrams() {
    let html = render(
        "= One\n\n== Intro\n\n[lini]\n----\n|box#intro| \"A\"\n|box#b| \"B\"\nintro -> b\n----\n",
    );
    assert_contains(&html, "<div class=\"diagram diagram-lini\"><svg");
    assert_contains(&html, "class=\"lini ");
    // The IDs of a diagram don't collide with those of the page.
    assert_eq!(html.matches("id=\"intro\"").count(), 1, "{html}");
    assert_contains(&html, "-intro\"");
}

#[test]
#[cfg(feature = "kroki")]
fn kroki_diagrams() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    // A server that answers like Kroki, and returns the requests.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for _ in 0..2 {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut request_line = String::new();
            reader.read_line(&mut request_line).unwrap();
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let body = String::from_utf8(body).unwrap();
            let response = if body.contains("error") {
                "HTTP/1.1 400 Bad Request\r\nContent-Length: 9\r\n\r\nBad input".to_owned()
            } else {
                let svg = "<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\">\
                           <g id=\"node1\"><text>ok</text></g></svg>";
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{svg}",
                    svg.len()
                )
            };
            reader.get_mut().write_all(response.as_bytes()).unwrap();
            requests.push(format!("{} {body}", request_line.trim()));
        }
        requests
    });

    // A unique source, so that the cache doesn't have it.
    let unique = format!("{:?}", std::time::SystemTime::now());
    let dir = book(&[
        (
            "book.toml",
            &format!(
                "[output.html.diagrams]\nkroki = \"http://{address}/\"\ngraphviz = \"kroki\"\n"
            ),
        ),
        ("src/SUMMARY.md", "- [Md](md.md)\n"),
        (
            "src/md.md",
            &format!(
                "# Md\n\n```dot\ndigraph {{ a -> b }} // {unique}\n```\n\n\
                 ```graphviz\nerror {unique}\n```\n\n```ditaa\nnot configured\n```\n"
            ),
        ),
    ]);
    let log = build(&dir);
    let requests = server.join().unwrap();
    assert_contains(
        &requests[0],
        "POST /graphviz/svg HTTP/1.1 digraph { a -> b }",
    );
    assert_contains(&requests[1], "POST /graphviz/svg HTTP/1.1 error");
    let md = read(&dir, "book/md.html");
    assert_contains(&md, "<div class=\"diagram diagram-graphviz\"><svg xmlns=");
    assert!(!md.contains("<?xml"));
    assert_contains(&md, "-node1\"><text>ok</text>");
    assert_contains(&log, "400 Bad Request: Bad input");
    assert_contains(&md, "<code class=\"language-graphviz\">error");
    // Only the configured languages are sent to the server.
    assert_contains(&md, "<code class=\"language-ditaa\">not configured");
}

#[test]
fn invalid_diagram_settings() {
    for (setting, message) in [
        (
            "plantuml = \"browser\"",
            "only Mermaid diagrams can be rendered by the browser",
        ),
        (
            "graphviz = \"native\"",
            "only PlantUML and Lini diagrams can be rendered by adocBook",
        ),
        (
            "puml = false",
            "`puml` in `output.html.diagrams` is another name for `plantuml`",
        ),
        ("mermaid = \"pele\"", "`pele` isn't a renderer"),
    ] {
        let dir = book(&[
            ("book.toml", &format!("[output.html.diagrams]\n{setting}\n")),
            ("src/SUMMARY.md", "- [One](one.adoc)\n"),
            ("src/one.adoc", "= One\n"),
        ]);
        let output = adocbook(dir.path(), &["build"]);
        assert!(!output.status.success());
        assert_contains(&String::from_utf8_lossy(&output.stderr), message);
    }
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
fn nested_includes() {
    let files = [
        ("src/SUMMARY.md", "- [One](sub/one.adoc)\n"),
        (
            "src/sub/one.adoc",
            "= One\n\ninclude::_a.adoc[]\n\ninclude::parts/_b.adoc[]\n\n\
             |===\na|\ninclude::parts/_b.adoc[]\n|===\n",
        ),
        ("src/sub/_a.adoc", "A\n\ninclude::_c.adoc[]\n"),
        (
            "src/sub/parts/_b.adoc",
            "B\n\ninclude::_d.adoc[]\n\ninclude::../_c.adoc[]\n",
        ),
        ("src/sub/_c.adoc", "Right C\n"),
        ("src/sub/parts/_d.adoc", "Right D\n"),
        // These have the same path, but relative to the root.
        ("_c.adoc", "Wrong\n"),
        ("parts/_d.adoc", "Wrong\n"),
    ];
    for safe_mode in ["safe", "unsafe"] {
        let config = format!("[asciidoc]\nsafe-mode = \"{safe_mode}\"\n");
        let dir = book(&[&files[..], &[("book.toml", &config)]].concat());
        let log = build(&dir);
        assert!(!log.contains("WARN"), "{log}");
        let html = read(&dir, "book/sub/one.html");
        assert_eq!(html.matches("Right C").count(), 3, "{html}");
        assert_eq!(html.matches("Right D").count(), 2, "{html}");
        assert!(!html.contains("Wrong"));
    }
}

#[test]
fn includes_outside_of_the_book() {
    let dir = book(&[
        ("book/src/SUMMARY.md", "- [One](sub/one.adoc)\n"),
        ("book/src/sub/one.adoc", "= One\n\ninclude::_part.adoc[]\n"),
        (
            "book/src/sub/_part.adoc",
            "include::../../../secret.txt[]\n\ninclude::../../../code.txt[]\n\n\
             include::/code.txt[]\n",
        ),
        ("book/code.txt", "Code\n"),
        ("secret.txt", "Secret\n"),
        ("code.txt", "Secret\n"),
    ]);
    assert!(adocbook(dir.path(), &["build", "book"]).status.success());
    let html = read(&dir, "book/book/sub/one.html");
    assert!(!html.contains("<p>Secret"));
    // These paths continue at the book's root.
    assert_eq!(html.matches("<p>Code").count(), 2, "{html}");

    fs::write(
        dir.path().join("book/book.toml"),
        "[asciidoc]\nsafe-mode = \"unsafe\"\n",
    )
    .unwrap();
    assert!(adocbook(dir.path(), &["build", "book"]).status.success());
    let html = read(&dir, "book/book/sub/one.html");
    assert_eq!(html.matches("<p>Secret").count(), 2, "{html}");
}

#[test]
fn warnings_in_included_files() {
    let dir = book(&[
        ("src/SUMMARY.md", "- [One](sub/one.adoc)\n"),
        ("src/sub/one.adoc", "= One\n\ninclude::_a.adoc[]\n"),
        (
            "src/sub/_a.adoc",
            "include::missing.adoc[]\n\ninclude::../parts/_b.adoc[]\n",
        ),
        ("src/parts/_b.adoc", "B\n\ninclude::missing.adoc[]\n"),
    ]);
    let log = build(&dir);
    for file in ["src/sub/_a.adoc:1", "src/parts/_b.adoc:3"] {
        let message = "include file not found: missing.adoc (included in src/sub/one.adoc)";
        assert_contains(&log, &format!("WARN {file}: {message}"));
    }
}

#[test]
fn encoding_of_includes() {
    let dir = book(&[
        ("src/SUMMARY.md", "- [One](one.adoc)\n"),
        (
            "src/one.adoc",
            "= One\n\ninclude::latin.txt[encoding=ISO-8859-1]\n\n\
             include::windows.txt[encoding=windows-1252]\n\n\
             include::bom.txt[]\n\ninclude::latin.txt[]\n",
        ),
        ("src/bom.txt", "\u{feff}== Heading\n"),
    ]);
    fs::write(dir.path().join("src/latin.txt"), b"Gr\xfc\xdfe\n").unwrap();
    fs::write(dir.path().join("src/windows.txt"), b"5 \x80 \x96 \xfc\n").unwrap();
    let log = build(&dir);
    assert_eq!(log.matches("WARN").count(), 1, "{log}");
    assert_contains(&log, "WARN src/one.adoc:9: ");
    let html = read(&dir, "book/one.html");
    assert_contains(&html, "<p>Grüße</p>");
    assert_contains(&html, "<p>5 € – ü</p>");
    assert_contains(&html, r#"<h2 id="heading">"#);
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

/// Returns the chapters in a `content-collections.json`.
fn content_collections(dir: &TempDir, path: &str) -> Vec<Value> {
    let mut index: Value = serde_json::from_str(&read(dir, path)).unwrap();
    serde_json::from_value(index["entries"].take()).unwrap()
}

const BLOG: &[(&str, &str)] = &[
    (
        "src/SUMMARY.md",
        "[Home](README.adoc)\n\n- [Blog](blog/index.adoc)\n  - [Old](blog/old.md)\n  \
         - [New](blog/new.adoc)\n",
    ),
    ("src/README.adoc", "Without a heading\n"),
    ("src/blog/index.adoc", "= Blog\n\n* An item\n"),
    (
        "src/blog/old.md",
        "---\ntitle: The old post\ndate: 2025-01-31\nauthor: Jane Doe\ndescription: Old\n\
         collection: blog\ntags: [a, \"b, c\"]\n---\n# Old\n\nOld text\n",
    ),
    (
        "src/blog/new.adoc",
        "= The *new* post & more\nJane Doe <jane@example.com>; John Doe\n2026-12-12\n\
         :description: New & shiny\n:page-collection: blog\n:page-tags: a, b c\n:page-draft:\n\
         :toc:\n\nA https://example.com[link], *bold & `code`*.footnote:[Note]\n\n* An item\n\n\
         NOTE: A note\n\nimage::x.png[]\n\n== Section\n\nTwo, from {revdate}\n\nThree\n\n\
         Four\n",
    ),
];

#[test]
fn content_collections_have_the_metadata() {
    let mut files = BLOG.to_vec();
    files.push((
        "book.toml",
        "[output.html]\ncontent-collections = true\nhidden-chapters = [\"blog/old.md\"]\n",
    ));
    // Written by the preprocessor mdbook-content-collections
    files.push(("src/content-collections.json", "{}"));
    let dir = book(&files);
    let log = build(&dir);
    assert!(!log.contains("WARN"), "{log}");
    let expected = [
        json!({
            "path": "blog/new.adoc",
            "url": "blog/new.html",
            "title": "The new post & more",
            "date": "2026-12-12T00:00:00Z",
            "author": "Jane Doe, John Doe",
            "description": "New & shiny",
            "collection": "blog",
            "tags": ["a", "b c"],
            "draft": true,
            "preview_html": "<p>A link, <strong>bold &amp; <code>code</code></strong>.</p>\n\
                             <p>Two, from 2026-12-12</p>\n<p>Three</p>",
        }),
        json!({
            "path": "blog/old.md",
            "url": "blog/old.html",
            "title": "The old post",
            "date": "2025-01-31T00:00:00Z",
            "author": "Jane Doe",
            "description": "Old",
            "collection": "blog",
            "tags": ["a", "b, c"],
            "draft": false,
            "preview_html": "<p>Old text</p>",
        }),
        // Without a date, in the order of SUMMARY.md
        json!({
            "path": "index.md",
            "url": "index.html",
            "title": "Home",
            "date": null,
            "author": null,
            "description": null,
            "collection": null,
            "tags": [],
            "draft": false,
            "preview_html": "<p>Without a heading</p>",
        }),
        json!({
            "path": "blog/index.adoc",
            "url": "blog/index.html",
            "title": "Blog",
            "date": null,
            "author": null,
            "description": null,
            "collection": null,
            "tags": [],
            "draft": false,
            "preview_html": "",
        }),
    ];
    let actual = content_collections(&dir, "book/content-collections.json");
    assert_eq!(actual, expected);
    // The front matter isn't rendered.
    let old = read(&dir, "book/blog/old.html");
    assert_contains(&old, r#"<h1 id="old">"#);
    assert!(!old.contains("2025-01-31"));
    // Nothing is written to the source directory, because `serve` watches it.
    assert_eq!(read(&dir, "src/content-collections.json"), "{}");
}

#[test]
fn content_collections_in_several_languages() {
    let mut files = BLOG.to_vec();
    files.extend([
        (
            "book.toml",
            "[output.html]\ncontent-collections = true\n\n[language.de]\n\
             asciidoc.attributes = { author = \"Erika@\" }\n",
        ),
        (
            "src/SUMMARY.de.md",
            "[Start](README.adoc)\n\n- [Blog](blog/index.adoc)\n",
        ),
        (
            "src/blog/new.de.adoc",
            "= Neuer Artikel\n:revdate: 2026-12-13\n:page-collection: blog\n:page-tags: ä\n\
             :page-draft: false\n\nText\n",
        ),
        (
            "src/blog/old.de.md",
            "---\ntitle: Alter Artikel\ncollection: blog\n---\nAlter Text\n",
        ),
    ]);
    let dir = book(&files);
    build(&dir);
    let titles = |path| -> Vec<_> {
        (content_collections(&dir, path).iter())
            .map(|entry| entry["title"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(
        titles("book/content-collections.json"),
        ["The new post & more", "The old post", "Home", "Blog"]
    );
    let path = "book/de/content-collections.json";
    assert_eq!(
        titles(path),
        ["Neuer Artikel", "Start", "Blog", "Alter Artikel"]
    );
    // The paths are those of the original, like the names of the pages.
    let expected = json!({
        "path": "blog/new.adoc",
        "url": "blog/new.html",
        "title": "Neuer Artikel",
        "date": "2026-12-13T00:00:00Z",
        "author": "Erika",
        "description": null,
        "collection": "blog",
        "tags": ["ä"],
        "draft": false,
        "preview_html": "<p>Text</p>",
    });
    assert_eq!(content_collections(&dir, path)[0], expected);
    assert!(dir.path().join("book/de/blog/new.html").exists());
}

#[test]
fn content_collections_report_invalid_metadata() {
    let dir = book(&[
        ("book.toml", "[output.html]\ncontent-collections = true\n"),
        (
            "src/SUMMARY.md",
            "- [A](sub/a.adoc)\n- [B](b.adoc)\n- [C](c.md)\n",
        ),
        (
            "src/sub/a.adoc",
            "= A\n:revdate: May 1\n:page-collection: blog\n",
        ),
        // Not in a collection
        ("src/b.adoc", "= B\n:revdate: May 2\n"),
        ("src/c.md", "---\ntags: 1\n---\n"),
    ]);
    let log = build(&dir);
    assert_contains(&log, "sub/a.adoc: the date `May 1` is ignored");
    assert!(!log.contains("May 2"), "{log}");
    assert_contains(
        &log,
        "c.md: the front matter isn't valid: tags: invalid type",
    );
}

#[test]
fn sitemap_has_all_languages() {
    let dir = book(&[
        (
            "book.toml",
            "[output.html]\nsitemap = \"https://example.com/book\"\n\
             hidden-chapters = [\"imprint.md\"]\nauto-chapters = [\"posts/*\"]\n\n\
             [language.de]\n\n[language.fr]\n",
        ),
        (
            "src/SUMMARY.md",
            "- [Intro](intro.adoc)\n- [Draft]()\n- [Sub](sub/README.md)\n- [New](new.adoc)\n\n\
             [Imprint](imprint.md)\n",
        ),
        ("src/intro.adoc", "= Intro\n:revdate: 2026-12-12\n"),
        ("src/intro.de.adoc", "= Intro\n:revdate: 2026-12-13\n"),
        ("src/intro.fr.adoc", "= Intro\n:revdate: 13 décembre\n"),
        (
            "src/sub/README.md",
            "---\ndate: 2026-12-14T23:30:00Z\n---\n# Sub\n",
        ),
        ("src/sub/README.fr.md", "# Sub\n"),
        ("src/new.adoc", "= New\n:page-draft:\n"),
        ("src/new.de.adoc", "= Neu\n"),
        ("src/imprint.md", "# Imprint\n"),
        ("src/posts/50% für A&B #1.md", "# Post\n"),
        ("src/sitemap.xml", "Old"),
    ]);
    let log = build(&dir);
    assert!(!log.contains("WARN"), "{log}");
    let links = |languages: &[(&str, &str)]| -> String {
        (languages.iter())
            .map(|(code, url)| {
                format!("    <xhtml:link rel=\"alternate\" hreflang=\"{code}\" href=\"{url}\"/>\n")
            })
            .collect()
    };
    let intro = links(&[
        ("en", "https://example.com/book/"),
        ("de", "https://example.com/book/de/"),
        ("fr", "https://example.com/book/fr/"),
    ]);
    let sub = links(&[
        ("en", "https://example.com/book/sub/index.html"),
        ("fr", "https://example.com/book/fr/sub/index.html"),
    ]);
    let expected = [
        ("", "    <lastmod>2026-12-12</lastmod>\n", &*intro),
        ("de/", "    <lastmod>2026-12-13</lastmod>\n", &*intro),
        ("fr/", "", &*intro),
        (
            "sub/index.html",
            "    <lastmod>2026-12-14</lastmod>\n",
            &*sub,
        ),
        ("fr/sub/index.html", "", &*sub),
        // The original is a draft.
        ("de/new.html", "", ""),
        ("imprint.html", "", ""),
        ("posts/50%25%20f%C3%BCr%20A&amp;B%20%231.html", "", ""),
    ];
    let expected: String = (expected.iter())
        .map(|(path, date, links)| {
            format!(
                "  <url>\n    <loc>https://example.com/book/{path}</loc>\n{date}{links}  </url>\n"
            )
        })
        .collect();
    let sitemap = read(&dir, "book/sitemap.xml");
    let urls = sitemap.split_once("xhtml\">\n").unwrap().1;
    assert_eq!(urls, expected + "</urlset>\n");
}

#[test]
fn sitemap_has_the_start_page_once() {
    let config = "[output.html]\nsitemap = \"https://example.com/\"\n";
    let dir = book(&[
        ("book.toml", config),
        ("src/SUMMARY.md", "- [A](a.adoc)\n- [B](index.adoc)\n"),
        ("src/a.adoc", "= A\n"),
        ("src/index.adoc", "= B\n"),
    ]);
    build(&dir);
    let sitemap = read(&dir, "book/sitemap.xml");
    assert_eq!(sitemap.matches("<loc>").count(), 2, "{sitemap}");
    // `index.html` is the second chapter.
    assert_contains(&sitemap, "<loc>https://example.com/a.html</loc>");
    assert_contains(&sitemap, "<loc>https://example.com/</loc>");
    // There is nothing to link to.
    assert!(!sitemap.contains("hreflang"));
}

#[test]
fn sitemap_needs_an_address() {
    for value in ["true", "\"/book/\"", "\"https://\"", "\"https://a.com/?b\""] {
        let dir = book(&[
            ("book.toml", &format!("[output.html]\nsitemap = {value}\n")),
            ("src/SUMMARY.md", "- [A](a.adoc)\n"),
            ("src/a.adoc", "= A\n"),
        ]);
        let output = adocbook(dir.path(), &["build"]);
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{value}: {log}");
        assert_contains(&log, "Invalid `output.html.sitemap`");
        assert!(!dir.path().join("book/sitemap.xml").exists());
    }
}

#[test]
fn content_collections_are_optional() {
    let dir = book(BLOG);
    build(&dir);
    assert!(!dir.path().join("book/content-collections.json").exists());
    // Without them, Markdown is the same as in mdBook.
    assert_contains(&read(&dir, "book/blog/old.html"), "date: 2025-01-31");
}

#[test]
fn auto_chapters() {
    let dir = book(&[
        (
            "book.toml",
            "[output.html]\nauto-chapters = [\"./blog/20*\", \"notes/**\"]\n\
             content-collections = true\n\n[language.de]\n",
        ),
        (
            "src/SUMMARY.md",
            "- [One](one.adoc)\n- [Listed](./blog/2024-listed.adoc)\n- [Two](two.adoc)\n",
        ),
        ("src/one.adoc", "= One\n\nxref:blog/2025-post.adoc[Post]\n"),
        ("src/two.adoc", "= Two\n"),
        ("src/blog/2024-listed.adoc", "= Other name\n"),
        (
            "src/blog/2025-post.adoc",
            "\u{feff}= It's a *post* & more\n:page-collection: blog\n\nThe post\n\n\
             include::_part.adoc[]\n",
        ),
        ("src/blog/2025-post.de.adoc", "= Der Artikel\n\nDeutsch\n"),
        (
            "src/blog/2026-post.md",
            "---\ntitle: Markdown post\n---\n# Heading\n\n{{#include part.txt}}\n",
        ),
        ("src/blog/part.txt", "Included in Markdown"),
        ("src/blog/_part.adoc", "Included in AsciiDoc\n"),
        ("src/blog/other.adoc", "= Other\n"),
        ("src/notes/README.adoc", "Without a heading\n"),
        ("src/notes/README.de.adoc", "Ohne Überschrift\n"),
        ("src/notes/deep/note.adoc", "= Note\n"),
        ("src/notes/_parts/part.adoc", "= Part\n"),
        ("src/notes/image.png", ""),
    ]);
    let log = build(&dir);
    assert!(!log.contains("WARN"), "{log}");

    let post = read(&dir, "book/blog/2025-post.html");
    assert_contains(&post, "<title>It’s a post &amp; more</title>");
    assert_contains(&post, "Included in AsciiDoc");
    assert!(!post.contains(r#"rel="prev""#) && !post.contains(r#"rel="next"#));
    let post = read(&dir, "book/blog/2026-post.html");
    assert_contains(&post, "<title>Markdown post</title>");
    assert_contains(&post, "Included in Markdown");
    assert!(!post.contains("title: Markdown"));
    assert_contains(&read(&dir, "book/notes/index.html"), "Without a heading");
    assert!(dir.path().join("book/notes/deep/note.html").exists());
    for path in [
        "blog/other.html",
        "blog/_part.html",
        "notes/_parts/part.html",
    ] {
        assert!(!dir.path().join("book").join(path).exists(), "{path}");
    }

    // Only the chapters in `SUMMARY.md` are in the navigation.
    for toc in ["book/toc.html", "book/de/toc.html"] {
        let toc = read(&dir, toc);
        assert_contains(&toc, r#"href="blog/2024-listed.html""#);
        assert_contains(&toc, "Listed");
        for path in ["2025-post", "2026-post", "notes/"] {
            assert!(!toc.contains(path), "{path} in {toc}");
        }
    }
    let print = read(&dir, "book/print.html");
    assert!(!print.contains("The post"), "{print}");

    // The translations have their own names.
    let post = read(&dir, "book/de/blog/2025-post.html");
    assert_contains(&post, "<title>Der Artikel</title>");
    assert_contains(&post, "Deutsch");
    assert!(!dir.path().join("book/blog/2025-post.de.html").exists());
    assert_contains(&read(&dir, "book/de/notes/index.html"), "Ohne Überschrift");
    assert_contains(&read(&dir, "book/de/blog/2026-post.html"), "Markdown post");

    let paths: Vec<_> = content_collections(&dir, "book/de/content-collections.json")
        .iter()
        .map(|entry| entry["path"].as_str().unwrap().to_owned())
        .collect();
    let expected = [
        "one.adoc",
        "blog/2024-listed.adoc",
        "two.adoc",
        "blog/2025-post.adoc",
        "blog/2026-post.md",
        "notes/index.md",
        "notes/deep/note.adoc",
    ];
    assert_eq!(paths, expected);
}

#[test]
#[cfg(feature = "search")]
fn auto_chapters_have_search_settings() {
    let dir = book(&[
        (
            "book.toml",
            "[output.html]\nauto-chapters = [\"blog/*\"]\n\n[output.html.search.chapter]\n\
             \"blog/a.adoc\" = { enable = false }\n\n[language.de]\n",
        ),
        ("src/SUMMARY.md", "- [One](one.adoc)\n"),
        ("src/one.adoc", "= One\n"),
        ("src/blog/a.adoc", "= A\n"),
        ("src/blog/a.de.adoc", "= A\n"),
        ("src/blog/b.adoc", "= B\n"),
    ]);
    build(&dir);
    for path in ["book", "book/de"] {
        let index = search_index(&dir, path);
        assert!(!index.contains("blog/a.html"), "{index}");
        assert_contains(&index, "blog/b.html#b");
    }
}

#[test]
fn auto_chapters_leave_out_drafts() {
    let dir = book(&[
        (
            "book.toml",
            "[output.html]\nauto-chapters = [\"blog/*\"]\n\n[language.de]\n",
        ),
        ("src/SUMMARY.md", "- [One](one.adoc)\n- [A](blog/a.adoc)\n"),
        ("src/one.adoc", "= One\n"),
        // In `SUMMARY.md`
        ("src/blog/a.adoc", "= A\n:page-draft:\n"),
        ("src/blog/b.adoc", "= B\n:page-draft:\n"),
        ("src/blog/b.de.adoc", "= B\n"),
        ("src/blog/c.md", "---\ndraft: true\n---\n# C\n"),
        ("src/blog/d.adoc", "= D\n"),
        ("src/blog/d.de.adoc", "= Entwurf\n:page-draft:\n"),
    ]);
    let log = build(&dir);
    assert_contains(&log, "Drafts that are left out: blog/b.adoc, blog/c.md");
    assert_contains(
        &log,
        "Chapters that aren't translated to `de`: one.adoc, blog/a.adoc, blog/d.adoc",
    );
    for language in ["", "de/"] {
        for (name, exists) in [("a", true), ("b", false), ("c", false), ("d", true)] {
            let path = format!("book/{language}blog/{name}.html");
            assert_eq!(dir.path().join(&path).exists(), exists, "{path}");
        }
    }
    // A translation that is a draft isn't used yet.
    assert_contains(&read(&dir, "book/de/blog/d.html"), "<title>D</title>");
}

#[test]
fn auto_chapters_report_problems() {
    let files = [
        (
            "book.toml",
            "[output.html]\nauto-chapters = [\"blog/*\", \"blgo/*\"]\n\n[language.de]\n",
        ),
        ("src/SUMMARY.md", "- [One](one.adoc)\n"),
        ("src/one.adoc", "= One\n"),
        ("src/blog/a.de.adoc", "= A\n"),
        ("src/blog/b.adoc", "= B\n\ninclude::missing.adoc[]\n"),
    ];
    let dir = book(&files);
    let log = build(&dir);
    assert_contains(
        &log,
        "`blgo/*` in `output.html.auto-chapters` doesn't match any file",
    );
    assert_contains(
        &log,
        "blog/a.de.adoc is left out, because it's a translation, and the original `a.adoc` \
         doesn't exist",
    );
    // Once for each language, like for other chapters
    assert_eq!(log.matches("src/blog/b.adoc:3").count(), 2, "{log}");

    // It could be a draft.
    let mut files = files.to_vec();
    files.push(("src/blog/c.md", "---\ntitle: A: B\ndraft: true\n---\n"));
    let output = adocbook(book(&files).path(), &["build"]);
    assert!(!output.status.success());
    let log = String::from_utf8_lossy(&output.stderr);
    assert_contains(&log, "Unable to add `blog/c.md`");
    assert_contains(&log, "the front matter isn't valid");
}
