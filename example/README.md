# Sample book

This book shows what adocBook can do, in English and German. You can read it
[online](https://mcpride.github.io/adocBook/). To build it yourself, run this in
the directory of this file:

```sh
adocbook serve --open
```

## Translating

The chapters are written in English. [Susi](https://github.com/mcpride/susi-the-cat)
keeps the German texts in `example.slp` and writes the German files, like
`index.de.adoc`, next to the English ones. You need Susi from its
[releases](https://github.com/mcpride/susi-the-cat/releases).

After you've changed an English text:

1. Run `susi-cli scan create example.slp`. New texts stay in English until
   they're translated, and changed texts keep their old translation.
2. Open `example.slp` in Susi. Translate the new texts and review those that are
   marked *For review*.
3. Run `susi-cli create example.slp`.

Don't edit the `.de.adoc` and `.de.md` files, because Susi overwrites them.
