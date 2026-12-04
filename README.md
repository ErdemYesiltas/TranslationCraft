# TranslationCraft

TranslationCraft is a desktop editor for i18next translation files. Open a folder, and it reads every JSON file under it by language and namespace. It shows what each language is missing or gets wrong, previews each text the way i18next renders it, and can translate with AI. Saving writes back only the files you changed, in their own formatting.

```text
┌ Open · Save │ Undo · Redo │ Add key                              find │ AI · Translate missing ┐
│ project, 6 keys   │ Türkçe  All 6 · To fix 4 · Problems 1 · Missing 3 │ game.info.rtp3          │
│ Languages         │ Key    Source              Translation    Status │ common · Done           │
│  en English Source│ hello  Hello {{name}}      Merhaba {{name}}  ✓   │ English: the source     │
│  tr Türkçe  33% ▬ │ bye    Bye                                   !   │ Türkçe: text, problems  │
│ Add language      │                                                  │ Preview: tags as styles │
│ Project: ICU      │                                                  │ Translate with AI · Del │
└ project · language · done · unsaved files · AI progress                                         ┘
```

## Features

- **i18next JSON v4**. TranslationCraft reads:
  - nested or flat keys
  - plurals, including ordinals (`_one`, `_ordinal_few`, …)
  - contexts (`friend_male`)
  - nesting (`$t(key)`)
  - interpolation with formats (`{{price, currency(EUR)}}`)
  - `fallbackLng`
  - custom separators and prefixes

  Each language gets the plural forms its own CLDR rules need.
- **ICU MessageFormat**, as `i18next-icu` reads it: plural, selectordinal and select, number, date and time with named styles and skeletons, `offset:`, `#`, and apostrophe quoting. When a project's texts look like ICU, the status bar offers to read them that way.
- **Preview**: each text rendered by a Rust port of i18next and `Intl`, with its tags drawn as what they mean (`{b}`, `<b>` and `[b]` bold; italic, strike-through, code; `<br/>` a line break). You fill in its variables; a select argument is picked from its keys, and a count shows the plural category it lands in.
- **Checks**: each translation is held to its source:
  - the same variables
  - the same tags (HTML, `<Trans>`'s `<1>…</1>`, BBCode)
  - no double spaces the source doesn't have
  - the same spaces at either end
  - no suffix glued to a variable (`{{city}}'de`)
  - no nesting of a key that doesn't exist

  ICU texts must also parse and give each plural every category its language has.
- **Statuses**: Done, Falls back, Missing, Same as source, Problem, Extra. You can filter by status and search with `"a phrase"`, `-not`, `key:`, `source:` and `text:`.
- **AI translation**:
  - **Providers**: Claude, OpenAI, OpenRouter, any other OpenAI-compatible endpoint, or a model on your own machine through Ollama, LM Studio or llama.cpp.
  - **What the model gets**: whole texts in batches, with their placeholders and tags to keep, the plural form or context each text is for, and translations the language already has as examples.
  - **Review**: every suggestion is checked like a translator's text and shown for you to edit or untick. Applying them is one undo step.
  - **API keys**: stored only in the system keychain.
- **Translation guide**: the project's own rules, picked with **Choose…** in the sidebar. It is a Markdown file (a `SKILL.md`), with its glossaries in a `glossary` folder beside it:

  ```text
  house-style/
    SKILL.md          how to translate: address form, capitals, numbers… (sent to the model with every batch)
    glossary/tr.tsv   source<TAB>target[|other target]<TAB>note, one term a line
  ```

  The choice is remembered per project, in the app's settings, so nothing is written into the folder. With none picked, TranslationCraft uses a `translationcraft/SKILL.md` it finds in the folder or above it, up to the repository's root. The model is told each text's terms, a translation that doesn't use a term's word is a problem, and the inspector lists the terms a text holds. A language without its own glossary uses its base language's (`pt-pt` → `pt`).
- **Editing**:
  - add keys (one key with every plural form, or one ICU plural)
  - add languages
  - make any language the source
  - mark a text as the same as its source on purpose
  - undo and redo
- **Project settings**: kept in a `translationcraft.json` beside the files, for example:

  ```json
  { "source": "en", "i18next": { "keySeparator": false, "icu": true } }
  ```
- **Languages**: the interface is in English and Turkish.

| Shortcut | Does |
| --- | --- |
| Cmd+O | Open a folder |
| Cmd+S | Save |
| Cmd+N | Add a key |
| Cmd+Z / Cmd+Shift+Z | Undo / Redo |

## Build and run

Rust 1.95 or newer:

```sh
cargo run --release -p translationcraft -- [folder]
cargo test --workspace
```

| Crate | What it is |
| --- | --- |
| `crates/app` (`translationcraft`) | The desktop app, built on [craft-libs](https://github.com/storytold/craft-libs) |
| `crates/core` (`translationcraft-core`) | Everything below the UI: reading and writing projects, the i18next and ICU engines, checks, and AI batching (no I/O). It builds for `wasm32-unknown-unknown`. |

## Tested against i18next itself

`oracle/` runs the test cases through real i18next 27, i18next-icu 2.7 and formatjs on Node, and writes the expected results into `crates/core/tests/oracle/`. The Rust tests compare each call with them. Calls that differ on purpose, such as styles ICU4X doesn't offer or CLDR data that differs between versions, are listed by cause in `formats.known.txt` and `icu.known.txt`. A test fails as soon as one of them starts to match, so the list stays honest.

To regenerate the expected results (Node 22, `TZ=UTC`):

```sh
cd oracle && npm ci && TZ=UTC npm run oracle
```

## License

MIT or Apache-2.0.
