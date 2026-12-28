# Extensions

An extension adds pages to Athena, for your devices: the apps of a phone, how a computer is doing, a picture of a screen. It
is one file that ends in `.wasm`. Anybody can make one, and nobody but its author vouches for it: install it if you know
where the file is from.

## Using one

* **Add it** under Extensions, on a computer in the row at the side and on a phone under Device. Athena shows what the file
  is, what it adds and what it asks for before anything is installed.
* **Read its licence and its notice** first, a page each: what it says, and what changes for you. It is installed only from
  the last of them, and only the very file you read about. Installing allows it nothing.
* **What it may do** is yours to say, for each device by itself. A right is a few commands, which you see as they are run, and
  why the extension wants them, in the words of its author. It is *Off* until you choose *Ask*, which shows you each command
  before it runs, or *Allow*. What you turn off is refused from the next command on.
* **Permissions** has all of it together: every extension and every device, what is allowed, one button that takes everything
  back, and what the extensions did: each command, where, when, and what came of it.
* **Another version** starts without any right, as does any other file by the same name. A device you forgot and paired again
  is a new one.
* **Open a page** in the menu of a device that is connected (•••), or from the extension itself, where the device Athena runs
  on is offered too.
* **Remove it**, and everything it kept is gone with it.

`athena extension` does the same in a terminal: see [the command line](cli.md#extensions).

A page runs while you look at it. Leaving it ends the extension, and whatever it was running on the device for you.

Athena's own are in [`extensions/`](../extensions), and use nothing another could not:

| Extension | What it adds |
| --- | --- |
| Apps | What is installed on a phone, how much room each app takes, and stopping, freezing, clearing or uninstalling one. |
| Overview | The battery, storage, memory and version of a phone, and of a computer with Linux as far as it says them. |
| Screenshot | A picture of a phone's screen, to look at and to save. |

## What keeps it apart

* It runs in an interpreter that gives it memory of its own and five functions, and nothing else: no file, no network, no
  clock, no other program. On a computer that is a process of its own, `athena-wasm-host`; on a phone Android isolates it
  under a user without a single permission. Each page that is open has its own.
* Should the interpreter ever be wrong, Linux still holds that process: it may read what the window tells it, write what it
  answers, and have memory. It can open nothing, connect to nothing and start nothing, and a machine that does not do this runs
  no extension. On macOS and Windows the interpreter is all there is.
* What it asks for goes to Athena, which looks at the rights you gave, each time. A command it runs has to be one its manifest
  names, word by word, and one you allowed for this device. It is run on the device you opened the page for and on no other,
  and gets its words as they are: no shell reads them.
* It does not draw. It says what is on its page and Athena shows it, so it looks like Athena in every theme and size. What
  Athena itself says about it stands above that.
* It never asks you for permission itself. The question is Athena's, says the command that is about to run, and stands alone
  on the page. A yes within half a second of it is none: that press was meant for something else.
* Before something is lost you are asked even where you chose *Allow*: the first command that a red button leads to waits for
  your yes.
* Memory (128 MB), work, and what it may keep (1 MB) are bounded. One that goes past them is ended, and its page says why.
* A right is worth what its commands can do. Where the extension fills a gap, Athena says in red that it may do anything, unless
  it knows that very command and what it does. A command without a gap is just what it says.

## Making one

An extension is a WebAssembly module, a manifest, and if you like its languages and a picture. `athena extension pack` puts
them together:

```text
files/
  extension.toml       the manifest
  languages/ro.po      its sentences in Romanian, and so on
  picture.png          64 × 64 pixels
```

```sh
cargo build --release --target wasm32-unknown-unknown
athena extension pack files target/wasm32-unknown-unknown/release/files.wasm
athena extension show com.example.files.wasm      # what it is, its licence, its notice, and the line that installs it
```

### The manifest

```toml
extension = 1                       # the version of all this
id = "com.example.files"            # never changes: it is what an extension is known by
name = "Files"
version = "1.0.2"                   # three numbers
summary = "What is on a phone."
author = "Somebody"
source = "https://example.com/files"   # if it is anywhere

[licence]                           # both of these are read and agreed to before it is installed
name = "Apache-2.0"
link = "https://www.apache.org/licenses/LICENSE-2.0"
explains = "Anybody may use it, change it and share it."
changes = "It comes as it is: nobody answers for what is lost by using it."

[notice]
explains = "It shows the files of a device, and deletes the one you choose."
changes = "Nothing, until you allow it something. What it deletes then is gone."

[[page]]
id = "files"
title = "Files"
for = ["phone", "computer"]         # without this, a page that is for no device

[[right]]
id = "list"                         # each is allowed by itself, for one device
name = "device.run"
commands = ["ls -1 /sdcard", "df -k"]
for = ["phone"]                     # without this, wherever a page can be opened
why = "To show what is on the phone."

[[right]]
id = "wifi"
name = "device.run"
commands = ["cmd wifi forget-network {number}"]
why = "To forget the network you choose."
```

Anything in it that is not known refuses all of it, with a line that says what.

A **command** is words with one space between them, the first of which is a program by its name alone. Each word is run as it
stands, or is a gap that the extension fills:

| Gap | What may stand there |
| --- | --- |
| `{word}` | One word of letters, digits and `._:@+-` that begins with a letter, a digit or `_`: a name, and never an option, a path or a second word. |
| `{number}` | Up to 20 digits. |
| `{any}` | One word, whatever is in it. |

Ask for as little as you need, and put what only looks and what changes something in rights of their own: a person allows the
first and wants to be asked about the second.

### In Rust

[`extensions/sdk`](../extensions/sdk) has what is needed. A page is a type:

```rust
use athena::{Button, Call, Does, Kind, Page, Part, Screen, sentence};

struct Files {
    said: String,
}

impl Page for Files {
    fn open(_page: &str, _device: Option<Kind>) -> Self {
        let said = match athena::run("ls", &["-1", "/sdcard"]) {
            Ok(ran) => ran.text().into_owned(),
            Err(denied) => athena::why(denied).to_string(),
        };
        Self { said }
    }

    fn heard(&mut self, _call: Call) {
        *self = Self::open("", None);
    }

    fn screen(&self) -> Screen {
        let mut screen = Screen::default();
        let lines = self.said.lines().map(|line| Part::Text(line.into()));
        screen.parts.extend(lines);
        let again = Button::new(sentence!("Look again"), Does::Tell("again".into()));
        screen.parts.push(Part::Buttons(vec![again.main()]));
        screen
    }
}

athena::extension!(Files);
```

`screen` is asked for whenever something was heard. `athena::show` shows something in the middle of long work. A test runs a
page on your computer with `athena::trial`, where a function of yours stands for the device; it fails when the page runs
something that no right in `extension.toml` is for.

### In any other language

A module exports its memory as `memory`, and `athena_call(length: i32)`. That is called when something happened: a JSON text
of `length` bytes says what. Until the function returns, the module may use these, imported from `athena`. An extension that
imports anything else is not started.

| Function | What it does |
| --- | --- |
| `input(at)` | Writes what happened to `at`. |
| `ask(at, length, bytes_at, bytes) -> i64` | Asks for something, in JSON, with bytes beside it if it takes any, and waits for the answer. Returns the length of the answer times 2³², plus how many bytes come with it. |
| `answer(at, bytes_at)` | Writes that answer to `at` and its bytes to `bytes_at`. |
| `show(at, length, bytes_at, bytes)` | Puts a screen, in JSON, with its bytes, in place of what is on the page. |
| `say(at, length)` | Why it is about to fail, for its page. |

**What it is told**, one at a time:

```json
{"open": {"page": "files", "device": "phone", "language": "ro"}}
{"pressed": "again"}
{"turned": {"id": "hidden", "on": true}}
{"chosen": {"id": "order", "option": "size"}}
{"written": {"id": "find", "text": "map"}}
"back"
```

`open` comes first and once: another page, or the same for another device, is another process. `back` comes only while the
screen says it has a way back.

**What it may ask for.** The name has a version. What is there once stays as it is, and something else will be another name.

| Ask | Answer |
| --- | --- |
| `{"device.run/1": {"program": "ls", "arguments": ["-1", "/sdcard"]}}` needs a right `device.run` with this command | `{"ran": {"code": 0, "error": "", "cut": false}}`, and what the program wrote as the bytes. `code` is absent when it was ended or the device does not say. On a computer it begins in the person's home folder, on a phone in `/`. A computer does not tell errors apart: they are among the bytes. After 120 seconds or 16 MB it is ended. |
| `{"kept.read/1": {"name": "order"}}` | `{"read": true}` and the bytes, or `{"read": false}` |
| `{"kept.write/1": {"name": "order"}}` with the bytes; with none, nothing is kept there any more | `"written"` |

Any of them can be answered `{"denied": {"right": "list"}}` when the person did not give that right or said no,
`{"denied": "unasked"}` when no right of the manifest is for it, `{"denied": {"failed": "why, for the person"}}`, or
`{"denied": "unknown"}` by an Athena that has no such service. Where the person chose to be asked, the answer waits for theirs.

**What is on its page**, from top to bottom:

```json
{"title": "com.example", "back": true, "parts": [
  {"heading": "Storage"},
  {"text": "A paragraph."},
  {"note": {"tone": "good", "text": "It is done."}},
  {"pair": {"name": "Version", "value": "1.2"}},
  {"meter": {"name": "Storage", "value": "95 GB of 238 GB", "percent": 40}},
  {"row": {"title": "First", "detail": "12 MB", "does": {"tell": "open:first"}}},
  {"buttons": [{"title": "Delete", "look": "danger", "does": {"tell": "delete"}}]},
  {"switch": {"id": "hidden", "title": "Hidden ones too", "on": false}},
  {"choice": {"id": "order", "options": [{"id": "name", "title": "By name"}, {"id": "size", "title": "By size"}], "chosen": "name"}},
  {"field": {"id": "find", "title": "Find"}},
  {"picture": {"width": 64, "height": 64, "rgba": {"at": 0, "length": 16384}, "title": "What it is of"}}
]}
```

A `tone` is `good`, `warn` or `bad`, a `look` is `main` or `danger`: by the second something is lost, and Athena asks before the
first command it leads to, so let that be the one that does it. A press can `tell` the extension something, `copy` a text,
or `save` a file, `{"save": {"name": "a.png", "file": {"at": 0, "length": 10}}}`; Athena does the last two itself. Pictures and
files are pieces of the bytes given with the screen. A picture is red, green, blue and how solid, a byte each, and has at most two
million pixels.

**Texts** are English. One as it is, a name or a number, is a JSON text. A sentence is an object, which Athena puts in the
language of the person from the extension's own file for it:

```json
{"text": "{app} is frozen.", "with": {"app": "com.example"}}
{"text": "{count} app", "many": {"text": "{count} apps", "count": 8}}
```

The file is an ordinary module with sections beside the program: `athena.manifest`, `athena.language.ro` for each language, and
`athena.picture`, 64 × 64 pixels of four bytes. `athena extension pack` writes them.

### Changing Athena's own

`cargo xtask extensions` builds them into `target/extensions/`, and opens every page once in the sandbox with nothing allowed.
`cargo xtask languages` brings their language files up to date with the code, and the gate runs their tests
(`extensions-check`). Why extensions are as they are is in [decision 1](decisions/0001-extensions.md), and why permissions are
in [decision 2](decisions/0002-permissions.md).
