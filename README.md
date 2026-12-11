# adocBook

adocBook erstellt Bücher aus AsciiDoc. Es basiert auf
[mdBook](https://github.com/rust-lang/mdBook) 0.5.4 und wird genauso bedient.
AsciiDoc- und Markdown-Kapitel dürfen gemischt werden.

```sh
cargo install --path .
adocbook init mein-buch
adocbook serve mein-buch --open
```

Ein Beispielbuch liegt in `example/`.

## Unterschiede zu mdBook

- Kapitel mit der Endung `.adoc` oder `.asciidoc` werden als AsciiDoc gelesen.
  Das Inhaltsverzeichnis bleibt `SUMMARY.md`.
- `include::` liest nur Dateien unterhalb des Buchverzeichnisses.
- `ifdef::env-adocbook[]` ist in adocBook wahr.
- Den Befehl `test` gibt es nicht.
- Wer ein eigenes `theme/index.hbs` hat, muss dort `css/asciidoc.css` einbinden.

AsciiDoc wird in `book.toml` eingestellt:

```toml
[asciidoc]
safe-mode = "safe"          # "unsafe": include:: darf alles lesen, "secure": nichts

[asciidoc.attributes]       # gelten für alle Kapitel
experimental = true
note-caption = "Hinweis"
produkt = "adocBook@"       # mit @ am Ende: Kapitel dürfen den Wert ändern
```

## Aufbau

- `src/` ist die Kommandozeile von mdBook. `src/book.rs` lädt das Buch und setzt
  den eigenen HTML-Renderer ein.
- `crates/adocbook-html/` ist ein Fork von `mdbook-html`. Neu sind
  `src/html/asciidoc.rs` und `front-end/css/asciidoc.css`, der Rest ist möglichst
  wenig geändert.
- Alles andere kommt als Abhängigkeit von mdBook. AsciiDoc liest
  [asciidoc-html5](https://github.com/asciidoc-rs/asciidoc-html5).

## Lizenz

[MPL-2.0](LICENSE), wie mdBook.
