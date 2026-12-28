# 0001: What an extension of Athena is

**Status:** the aim is the owner's (2026-12-27: Athena gets extensions, as Peersus has them, and a package is made for one
application). The particulars below are proposed, and built.

## Context

Athena reaches a phone's shell and a computer's, with the rights of their person. Whatever runs beside that, unbounded, has
all of it. The extensions of our other applications taught what to keep and what to leave: a process for each, rights that are
checked at every request, everything shown by the application itself; and native programs, a store and a canvas, which cost
the most and which nothing here needs yet.

## Decision

| Rule | Why |
| --- | --- |
| An extension is WebAssembly and nothing else | Only a sandbox makes a right true. A native one would have the shell without asking |
| It is one file: the module, with its manifest, its languages and its picture in custom sections | Nothing to unpack, no path to escape from, and the digest of the file is what was read and what runs |
| Each page that is open is a process of its own, which reaches nothing but two pipes: on a computer the program `athena-wasm-host`, on Android an isolated service. Linux refuses it everything else (a seccomp filter, `athena-plugin-runtime/src/shut.rs`), so that this holds when the interpreter is wrong. The window starts it and ends it with the page; the background service only runs programs on a device for it | It fails alone, a page for one device never waits for another, and at rest there is none |
| It draws nothing. It says what is on its page, headings, rows, buttons, fields, pictures, and Athena shows them | It looks like Athena, in every theme, size and language, for a keyboard and for a reader, on both systems; and it cannot look like a question of Athena's own |
| A page belongs to a kind of device, and stands in the menu of such devices; or it stands by itself | What a person wants is done to a device. They choose it, not the extension |
| It asks for a right by name, with the reason. Installing gives none ([0002](0002-permissions.md)) | Rights given with one yes are given to get on |
| The right to run something names the commands ([0002](0002-permissions.md)). Athena hands each its words as they are, with no shell between: a phone gets them quoted, a computer as they stand (`words` in the shell protocol) | "Run `screencap -p` on the phone you open it for" can be understood and is kept. A line for a shell can be anything |
| It works on the device its page was opened for, by a number that ends with the page | A key or an address says who somebody is, and works after it was meant to |
| What a press may do without the extension is said with the button: copy this, save this | The person's press is the permission. The extension never holds the clipboard or a path. Opening an address waits for an extension that needs it: an address can carry away what the extension knows |
| Pictures are plain pixels, bounded | No decoder of Athena's reads bytes from elsewhere |
| Rights belong to the very file. Another file with the same name starts without any | A name proves nothing about who made it |
| What is offered to extensions is one table: service, version, the right it needs, its bounds. What is there once stays; something else is a new version beside it | An extension that was built once goes on working |
| A right without a service is refused, and so is anything a manifest says that is not known | Asking for something that does nothing teaches people to accept everything |
| Memory, work, answers and time are bounded, and one that goes past them is ended, with the reason on its page | It cannot stop, slow or fill Athena |

## Rejected

- **Programs and libraries of the system.** See the first rule. Whoever needs one has the `athena` command.
- **A canvas.** It would need fonts, themes, keys and accessibility a second time, in each extension.
- **A right to every device.** Until something real needs it, and then as a right of its own.
- **A store now.** An extension is a file, brought by hand. A store would add who approves, with what key, and what a phone
  asks another computer for. It is a decision of its own.

## Consequences

- The contract is `crates/athena-plugin-api`, in code, and [`docs/extensions.md`](../extensions.md), for people; a test reads
  every example there. What an extension in Rust is written with is `extensions/sdk`.
- Who runs one is `crates/athena-plugin-runtime`, who keeps and answers it is `athena-app` (`extensions.rs`), and what differs
  between a computer and a phone is one trait, `Place` in `athena-view`.
- Athena's own are in `extensions/`, a workspace apart, and use nothing that others could not.
- A phone answers for itself only through its own wireless debugging, as its terminal does.

## Review when

Something that many want cannot be written with the table, or needs more than one device at a time.
