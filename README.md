# adocBook

[![CI](https://github.com/mcpride/adocbook/actions/workflows/ci.yml/badge.svg)](https://github.com/mcpride/adocbook/actions/workflows/ci.yml)

adocBook turns AsciiDoc files into an online book with navigation, search and
themes. It's based on [mdBook](https://github.com/rust-lang/mdBook) 0.5.4 and
works the same way, so
[mdBook's documentation](https://rust-lang.github.io/mdBook/) applies here too.
A book can mix AsciiDoc and Markdown chapters.

## Getting started

Download adocBook for Windows or Linux from the
[latest release](https://github.com/mcpride/adocbook/releases/latest) and unpack
it into a directory that's in your `PATH`.

On macOS, or if you prefer, build it yourself. This needs
[Rust](https://www.rust-lang.org/tools/install) 1.89 or later:

```sh
cargo install --locked adocbook
```

Then create a book and open it in your browser:

```sh
adocbook init my-book
adocbook serve my-book --open
```

The pages update whenever you save a change. To only write the HTML files, run
`adocbook build my-book`.

See what it looks like in the
[sample book](https://mcpride.github.io/adocbook/), which is in English and
German. Its source is in [`example/`](example/).

## Differences from mdBook

- Chapters that end in `.adoc` or `.asciidoc` are read as AsciiDoc. The table of
  contents is still `SUMMARY.md`.
- `include::` only reads files in the book's directory, unless you change
  `safe-mode`.
- The `env-adocbook` attribute is set, so you can use `ifdef::env-adocbook[]` for
  content that should only appear in adocBook.
- There's no `test` command.
- Chapters can be left out of the navigation and of `SUMMARY.md`, see
  [below](#chapters-outside-the-navigation).
- Chapters can have a date, tags and other metadata, for example for a blog, see
  [below](#content-collections).
- adocBook can write a sitemap for search engines, see [below](#sitemap).
- Mermaid, PlantUML, Lini and other diagrams work without a preprocessor, also in
  AsciiDoc, see [below](#diagrams).
- If your book has its own `theme/index.hbs`, add this line to its `<head>`:

  ```html
  <link rel="stylesheet" href="{{ resource "css/asciidoc.css" }}">
  ```

  And for [diagrams](#diagrams), add these lines, the first to its `<head>` and the
  others after `book.js`:

  ```html
  {{#if diagrams}}<link rel="stylesheet" href="{{ resource "css/diagrams.css" }}">{{/if}}
  {{#if mermaid}}
  <script src="{{ resource "pele.js" }}"></script>
  <script src="{{ resource "mermaid.js" }}"></script>
  {{/if}}
  ```

## AsciiDoc settings

The settings for AsciiDoc go in `book.toml`:

```toml
[asciidoc]
# Which files include:: may read:
# "safe" (default): files in the book's directory, "unsafe": any file, "secure": none
safe-mode = "safe"

# Document attributes for all chapters
[asciidoc.attributes]
experimental = true         # false unsets an attribute
note-caption = "Hint"
product = "adocBook@"       # the @ at the end lets chapters change the value
```

## Books in several languages

To translate a book, add a table for each language to `book.toml`. This adds
German to an English book:

```toml
[book]
title = "My Book"
language = "en"

[language.de]
title = "Mein Buch"

[language.de.asciidoc.attributes]   # in addition to [asciidoc.attributes]
website = "https://example.com/de"
```

Put the translation of each file next to the original, with the language in its
name:

```
src/
  SUMMARY.md
  SUMMARY.de.md      translated chapter names
  intro.adoc
  intro.de.adoc      translated chapter
```

- The German book is written to `book/de/`. Every page links to the same page in
  the other languages.
- Anything that isn't translated yet appears in the original language.
- Tooltips, the search and captions such as "Note" are in the language of the
  book if adocBook has a translation. Currently, there's one for German. To add a
  language, translate
  [`de.json`](crates/adocbook-html/front-end/locales/de.json) and add the file to
  [`locale.rs`](crates/adocbook-html/src/locale.rs).
- Links to other chapters stay the same in the translation, like
  `xref:intro.adoc[Einleitung]`.
- Files that a chapter includes aren't replaced by their translations. Include the
  translated file instead, like `include::part.de.adoc[]`.
- The chapters and their order always come from `SUMMARY.md`. The translated
  summary only changes their names.

You can translate the files by hand or with a tool. The sample book uses
[Susi](https://github.com/mcpride/susi-the-cat).

## Chapters outside the navigation

Pages like an imprint, drafts or blog posts that you list on a page of their
own can be left out of the navigation:

```toml
[output.html]
hidden-chapters = ["imprint.adoc", "drafts/**", "blog/*.adoc"]
```

The entries are paths like in `SUMMARY.md`, or patterns: `*` stands for any
characters in a directory, `**` for any directories. So `blog/*.adoc` hides
`blog/post.adoc`, but not `blog/2026/post.adoc`. An entry that doesn't match
any chapter is an error.

The chapters still have to be in `SUMMARY.md`, unless they are
[added automatically](#chapters-that-arent-in-summarymd). A link that isn't in the
list doesn't get a number, which suits a page like an imprint at the end:

```markdown
- [Introduction](intro.adoc)
- [Installation](install.adoc)

[Imprint](imprint.adoc)
```

These chapters and their sub-chapters are rendered as usual, but they aren't in
the sidebar or on the print page, and the arrows to the previous and next
chapter skip them. Link to them yourself, for example from a footer or from a
page that lists the blog posts.

They're still published, and the search finds them. To change that, turn the
search off for chapters or whole directories:

```toml
[output.html.search.chapter]
"imprint.adoc" = { enable = false }
"drafts" = { enable = false }
```

### Chapters that aren't in `SUMMARY.md`

If you don't want to add every blog post to `SUMMARY.md`, let adocBook find them:

```toml
[output.html]
auto-chapters = ["blog/20*"]
```

The patterns are like those in `hidden-chapters`. Every AsciiDoc or Markdown file
that matches is added to the book, but not to the navigation. To list the posts on
a page, use [content collections](#content-collections).

- The name of the chapter is its heading, also in the translations.
- Chapters that are in `SUMMARY.md` stay where they are.
- Files and directories that start with `_` are left out, so you can use them for
  includes.
- Drafts are left out, too. These are chapters with `:page-draft:` in the header, or
  `draft: true` in the [front matter](#content-collections) of Markdown chapters.
  Only `adocbook serve` shows them, so run `adocbook build` before you publish the
  book.

## Content collections

adocBook can write a list of all chapters with their metadata, for example to
show the latest blog posts on a page. It's turned off by default:

```toml
[output.html]
content-collections = true
```

In AsciiDoc, the metadata is in the header of the chapter:

```asciidoc
= My first post
:author: Jane Doe
:revdate: 2026-12-31
:description: What this blog is about
:page-collection: blog
:page-tags: rust, asciidoc
:page-draft:
```

Markdown doesn't have a header, so a chapter can start with front matter in YAML
instead. It isn't shown on the page:

```markdown
---
author: Jane Doe
date: 2026-12-31
description: What this blog is about
collection: blog
tags: [rust, asciidoc]
draft: true
---

# My first post
```

Everything is optional. The date has to be like `2026-12-31` or
`2026-12-31T10:30:00Z`. The title is the heading of the chapter, unless the front
matter has a `title`. Values that are the same for all AsciiDoc chapters can be
set in [`[asciidoc.attributes]`](#asciidoc-settings), like `author = "Jane Doe@"`.

The list is in `content-collections.json` in the directory of the book, with the
latest chapters first and those without a date last:

```json
{
  "entries": [
    {
      "path": "blog/first-post.adoc",
      "url": "blog/first-post.html",
      "title": "My first post",
      "date": "2026-12-31T00:00:00Z",
      "author": "Jane Doe",
      "description": "What this blog is about",
      "collection": "blog",
      "tags": ["rust", "asciidoc"],
      "draft": true,
      "preview_html": "<p>The first paragraphs, without links and images</p>"
    }
  ]
}
```

This page lists the posts in the collection `blog`:

```asciidoc
= Blog

++++
<ul id="posts"></ul>
<script type="module">
  const response = await fetch(path_to_root + 'content-collections.json');
  const { entries } = await response.json();
  for (const post of entries) {
    if (post.collection === 'blog' && !post.draft) {
      const link = document.createElement('a');
      link.href = path_to_root + post.url;
      link.textContent = post.title;
      const item = document.createElement('li');
      item.append(link, ' – ', new Date(post.date).toLocaleDateString(document.documentElement.lang));
      document.getElementById('posts').append(item);
    }
  }
</script>
++++
```

- The list has all chapters of the book, including
  [hidden ones](#chapters-outside-the-navigation) and drafts. `page-draft` only
  sets `draft` in the list. The page is still published, unless it was
  [added automatically](#chapters-that-arent-in-summarymd).
- Each [language](#books-in-several-languages) has its own list, like
  `de/content-collections.json`, with the metadata of the translated chapters.
  `path_to_root` leads to the one in the language of the page.
- Browsers don't load the list if you open the HTML files directly. Use
  `adocbook serve` to see the page.

The format is that of
[mdbook-content-collections](https://github.com/saylesss88/mdbook-content-collections),
with `url` in addition. If you used that preprocessor, remove it from `book.toml`
and delete `src/content-collections.json`.

## Sitemap

adocBook can write a [sitemap](https://www.sitemaps.org/), a list of all pages that
helps search engines to find them. Set `sitemap` to the address that you publish the
book at:

```toml
[output.html]
sitemap = "https://example.com/book/"
```

The list is in `sitemap.xml` in the directory of the book.

- It has the pages in all [languages](#books-in-several-languages), with links
  between the translations. Pages that aren't translated yet are only listed in the
  original language.
- The date of a page is `:revdate:` in the header of an AsciiDoc chapter, or `date` in
  the [front matter](#content-collections) of a Markdown chapter. It has to be like
  `2026-12-31`. Pages without a date are listed without one.
- The first chapter is listed with the address of the book, because it's the start
  page.
- [Hidden chapters](#chapters-outside-the-navigation) are listed, drafts aren't.

To tell search engines about the sitemap, add this line to the `robots.txt` at the
root of your site. If that's where the book is, create the file in `src/`:

```
Sitemap: https://example.com/book/sitemap.xml
```

## Diagrams

Code blocks in the language of a diagram are shown as diagrams:

````markdown
```plantuml
Alice -> Bob: Hello
```
````

In AsciiDoc, use `[source,plantuml]`, or `[plantuml]` like in
[Asciidoctor Diagram](https://docs.asciidoctor.org/diagram-extension/latest/), with
a listing (`----`) or literal (`....`) block. A title like `.Flow` is shown above the
diagram. Paragraphs with `[plantuml]` stay text, because AsciiDoc changes their
characters, like `->` to an arrow.

```asciidoc
.Flow
[mermaid]
----
flowchart LR
  A[AsciiDoc] --> B[Diagram]
----
```

These languages work without any settings:

| Language | Names | Drawn by |
|---|---|---|
| [Mermaid](https://mermaid.js.org/) | `mermaid` | [Pele](https://github.com/obsidianmd/pele) in the browser |
| [PlantUML](https://plantuml.com/) | `plantuml`, `puml` | [plantuml-core](https://github.com/bjornharrtell/plantuml-rs) when the book is built |
| [Lini](https://github.com/monfa-red/lini) | `lini` | [Lini](https://github.com/monfa-red/lini) when the book is built |

- Neither Java nor Node.js is needed, and the book works offline.
- Pele supports the diagram types of Mermaid 12.1. Only pages with Mermaid diagrams
  load it. Without JavaScript, the source is shown as code.
- plantuml-core is a young port of PlantUML to Rust, so not every diagram looks like
  in PlantUML yet. `@startuml` and `@enduml` can be left out. `!include` reads files
  like `include::` in AsciiDoc, depending on `safe-mode`. The C4 library and the
  themes of PlantUML are included, like `!include <C4/C4_Container>`.
- Mermaid and Lini diagrams have the colors of the current theme, PlantUML diagrams
  have their own.
- The source of a diagram isn't searched.
- If a diagram has an error, it's shown as code, with a warning in the log.

### Kroki

A [Kroki](https://kroki.io/) server can draw many more languages, like `graphviz`
(also `dot`), `d2`, `ditaa`, `bpmn`, `nomnoml` and `structurizr`, or the ones above,
when the language in Kroki can do more. The diagrams are sent to the server when the
book is built, not by the readers' browsers, and kept in a cache in the temporary
directory. As that means sending them to someone else, nothing is sent unless you set
it:

```toml
[output.html.diagrams]
# The server, by default https://kroki.io. You can run your own.
kroki = "https://kroki.example.com"
graphviz = "kroki"
plantuml = "kroki"
```

Includes in diagrams for Kroki aren't read.

### Settings

Each language in `[output.html.diagrams]` can be:

- `"browser"`: drawn by Pele in the browser, only for `mermaid`.
- `"native"`: drawn by adocBook, only for `plantuml` and `lini`.
- `"kroki"`: drawn by the Kroki server.
- `true`: the default for the language, or Kroki for the others.
- `false`: not a diagram, but code. For example, to keep the code for a preprocessor
  like `mdbook-mermaid`.

When you build adocBook yourself, the features `plantuml`, `lini` and `kroki` can be
turned off to make it smaller.

## How it's built

- `src/` is mdBook's command line. `src/book.rs` loads the book and plugs in
  adocBook's own HTML renderer. `src/language.rs` builds the translations.
- `crates/adocbook-html/` is that renderer, a fork of `mdbook-html`. It adds
  `src/html/asciidoc.rs` and `front-end/css/asciidoc.css`, and changes as little
  as possible elsewhere.
- [asciidoc-html5](https://github.com/asciidoc-rs/asciidoc-html5) converts
  AsciiDoc to HTML.
- Everything else is a regular dependency on mdBook's crates.

## Releases

Every push to `main` goes through
[semantic-release](https://semantic-release.gitbook.io/). It derives the next
version from the commit messages, which follow
[Conventional Commits](https://www.conventionalcommits.org/):

| Commit message                                      | Release               |
|-----------------------------------------------------|-----------------------|
| `fix: …`                                            | patch (0.1.0 → 0.1.1) |
| `feat: …`                                           | minor (0.1.0 → 0.2.0) |
| `feat!: …` or with a `BREAKING CHANGE:` footer      | major (0.1.0 → 1.0.0) |
| `docs: …`, `ci: …`, `test: …`, `refactor: …`, …     | none                  |

[`ci.yml`](.github/workflows/ci.yml) describes the steps.

## License

[MPL-2.0](LICENSE), like mdBook. Pele, in `crates/adocbook-html/front-end/diagrams/`,
is under the [MIT License](crates/adocbook-html/front-end/diagrams/PELE-LICENSE.txt).
plantuml-core and Lini are under the MIT License, and graphviz-pure, which
plantuml-core uses, is under the
[Eclipse Public License 2.0](https://www.eclipse.org/legal/epl-2.0/).
