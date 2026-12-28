# Languages

English is written in the code, as whole sentences. Every other language is a file: a gettext file, found by the English
text. A file changes words and nothing else.

## For whoever uses Athena

What everything is written in follows the device, unless you choose otherwise: **Computer → Language** on a computer,
**Device → Language** on a phone. It holds for the window, for notifications and for the panel that asks for a permission. The
command line speaks English.

* The file of your language is fetched once, and looked for again once a day, as translations get better after a version is
  out. What is not translated yet stays in English.
* On a device in English nothing is fetched. A server is asked which languages there are only when you open the choice.
* It is fetched over HTTPS from the `languages` branch of Athena's repository on GitHub. Nothing about you or your devices
  goes along but the address your connection has, which any server sees.
* **Add a file…** takes a file of your own. It goes before a fetched one of the same language until you remove it.

The files are in the folder `languages` of the state folder, and the choice is the setting `language`.

## For whoever translates

A file has a header and one entry for each sentence. Start from [`languages/messages.pot`](../languages/messages.pot), or
from a language that is there:

```
msgid ""
msgstr ""
"Language: ro\n"
"X-Language-Name: Română\n"
"X-Translation: person\n"
"Plural-Forms: nplurals=3; plural=(n==1 ? 0 : (n==0 || (n%100 > 0 && n%100 < 20)) ? 1 : 2);\n"

msgid "Forget {name} and remove the saved connection?"
msgstr "Uiți {name} și ștergi conexiunea salvată?"
```

* `{name}` is a place for something that is no text of Athena's. Every place of the English text has to be in the
  translation, wherever it belongs there. One that does not fit is not used.
* `X-Translation` is `ai` when a machine translated it. The list of languages says so.
* `1,234,567.8` and `1,234` are sentences too: how the language writes numbers.
* See it at once with **Add a file…**, or as pictures of every page:
  `XEN_TEST_LANGUAGE=../../languages/0.1.0/ro.po XEN_TEST_FRAMES=<folder> cargo test -p athena-desktop page_previews`.

**Translate Athena ↗** under the choice of language leads to where a file is offered.

## For whoever changes the code

Whatever a person reads is a sentence of [`athena_api::sentence!`](../crates/athena-api/src/sentence.rs), written where it is
said. The service does not know which language the window is in, so a sentence crosses between processes as its English text
with what stands in its places, and is translated where it is shown.

| Where | How |
| --- | --- |
| Rust | `sentence!("the device could not be reached: {reason}", reason = error)`. What stands in a place may be a sentence itself, and is translated too |
| With a number | `sentence!("{count} device", "{count} devices", count = found)` |
| One English text that means two things | `sentence!("a state" => "Open")` |
| The interface | The same as `t!(…)`; `plain(…)` is what reads the same in every language: a name, a number, a command. A bare text cannot be drawn: it does not compile |
| Java | `Words.of(context, "Connecting on port {port}…", "port", port)` |
| A table of texts | `title!("…")` where the text stands, `Sentence::titled(text)` where it is shown |

`cargo xtask languages` gathers them into `languages/messages.pot` and brings every file in `languages/<version>/`, and the
offer beside them, up to date: what is new is empty, what is gone is dropped. `cargo xtask languages-check`, which is part of
the gate, says when that was forgotten and when a translation does not fit.

The files are not kept on this branch. `languages/<version>/` is a copy of the same folder on the branch `languages`, from
where they are fetched: a new version has a folder of its own there. Publishing is copying it.

The reading, keeping and gathering is `vendor/axxa-languages`, which our other applications have too. What Athena adds is
when it asks (`athena-app/src/languages.rs`) and how (`athena-net/src/web.rs`).
