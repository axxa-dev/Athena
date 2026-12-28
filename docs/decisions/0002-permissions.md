# 0002: What a person allows an extension

**Status:** the aim is the owner's (2026-12-28: one logic of extensions and permissions in all our applications, a page for
permissions, a licence and a notice obligatory with every extension, and none does anything without the person's agreement
after it is installed). The particulars are Athena's, agreed with Attyx, Minerva and Peersus, and built. It takes the place of
what [0001](0001-extensions.md) says of rights.

## Context

A right named programs, `pm` or `cat`, and one switch gave it for every device. Both said less than they let happen: `pm` lists
what is installed and removes it, `cat` reads any file, and what was allowed for one phone held for the computer paired next
month. Before something was lost, the question was asked in the words of the extension.

## Decision

| Rule | Why |
| --- | --- |
| A manifest carries a licence and a notice, each with what it says and what changes for the person. One without them is refused | Whoever installs something is told before, by its author |
| It is installed only with the digest of the file whose licence and notice were agreed to, in the window and in a terminal alike | What was read is what is installed, and there is no way around reading |
| Installing allows nothing. A right is given later, for one device, by its key: off, asked each time, or allowed | "It may stop apps" says nothing without "where" |
| A right is a list of commands, word by word. Where the extension chooses, there is a gap of a kind: `{word}`, `{number}`, or `{any}` | The person reads what will be run and nothing else is |
| What cannot be told beforehand is said to be everything: any command with a gap, but a few that are known as a whole (`KNOWN` in `form.rs`) | A list of dangerous programs never ends. So the unknown is dangerous, and not the other way around |
| Every command is looked up when it is asked for, in what is allowed then, and once more after the person said yes to it | What is turned off is off at once, with the page still open and with a question still on it |
| The question before a command is Athena's, out of the command itself, alone on the page. A yes within half a second is none | The extension cannot word it, stand beside it, or have a press land on it that was meant for something else |
| The first command that a button leads to by which something is lost is asked about, also where it is allowed | A press beside the right place must not cost an app and its data |
| Every command that ran, and every one refused by the person, is written down: whose, where, when, what came of it. It stays when the extension goes | What was allowed is known only by what was done with it |
| One page has all of it, by extension and by device, and takes everything back with one press | What cannot be found cannot be taken back |
| Another file by the same name starts without any right. So does a device that was forgotten and paired again | Neither a name nor a place says who somebody is |

## Rejected

- **One question for everything when a page is opened.** It is answered with yes to get on.
- **The extension's own words before something is lost.** They were in the contract (`sure`) and are taken out.
- **Choices and patterns in a command** (`{a|b}`, `*`). Two commands say the same and are read without learning anything.
- **Rights that stay when an extension is updated.** They need somebody who vouches for both versions: a store with a key. Until
  then each version is allowed anew.
- **A right for a program with whatever follows it.** `{any}` for each word says so, in red.

## Consequences

- The commands are in `athena-plugin-api/src/form.rs`; what is given, the agreement and the record in `athena-app/src/extensions`;
  the pages in `athena-ui/src/native/{extensions,permissions}.rs`.
- Nothing had been published, so the first version of the contract changed in place. Rights given before this are gone.
- The licence, the notice and the questions are drawn by each application from its own parts. What is common is the rule.

## Review when

There is a signed store, or an extension that many want needs a command that cannot be written this way.
