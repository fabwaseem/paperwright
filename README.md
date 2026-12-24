<p align="center">
  <img src="assets/logo.svg" alt="" width="112">
</p>

<h1 align="center">Paperwright</h1>

<p align="center">See what changed in a contract, what a PDF still gives away, and take names out with proof. On your own computer.</p>

<p align="center">
  <a href="https://github.com/fabwaseem/paperwright/actions/workflows/ci.yml"><img src="https://github.com/fabwaseem/paperwright/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://github.com/fabwaseem/paperwright/releases"><img src="https://img.shields.io/github/v/release/fabwaseem/paperwright?include_prereleases&label=release" alt="Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-AGPL--3.0--only-1f4d3d" alt="Licence: AGPL-3.0-only"></a>
</p>

![Two versions of a tenancy agreement side by side, with every changed word in a list](docs/screenshots/compare.png)

## Why it exists

Three moments go wrong with PDFs. You sign a new version without knowing what was changed. You send a file that still holds an old draft or the text under a black box. You hand over documents and one name is still in them.

Web tools can help, but then your papers are on someone else's server. Paperwright does all three on your computer, and says what it could not look at.

It is also a normal PDF program for reading, commenting, filling, signing and rearranging pages.

## What it does

**Before you sign.** Compare two versions by their words. New line breaks are ignored, moved clauses are recognised, and changes to amounts, dates and words such as "not" are pointed out. Save the list as a PDF.

**Before you send.** See what a PDF still gives away: covered text, earlier versions, attachments, photo locations, author names.

![What a PDF still gives away, listed beside its page](docs/screenshots/check.png)

**Before you hand over.** Take names out of one file or a whole folder. Text and pixels are removed, not covered. Each copy is opened and searched again before it is saved, and you get a record.

![One list of names for many files, with every place found](docs/screenshots/many.png)

**Pages as sheets.** Drag them into order, turn them, or carry them to another document.

![The pages of a document laid out as sheets](docs/screenshots/organise.png)

**And the everyday work.** Tabs, search, comments, forms, visual signatures, editing a line of text, merging, splitting, compressing, passwords, watermarks, and the same steps for many files.

![Filling in and signing a form](docs/screenshots/fill.png)

## Download

This is version 0.1.0, the first release. Nobody outside the project has tried it yet. Every file is on the [releases page](https://github.com/fabwaseem/paperwright/releases).

| System | File | Needs |
|---|---|---|
| Windows | `Paperwright_0.1.0_x64-setup.exe` | Windows 10 or 11, 64-bit |
| Linux | `Paperwright_0.1.0_amd64.AppImage`, `.deb` or `.rpm` | 64-bit Intel or AMD, a recent system with WebKitGTK 4.1 |
| macOS | `Paperwright_0.1.0_aarch64.dmg` (Apple silicon) or `Paperwright_0.1.0_x64.dmg` (Intel) | macOS 13.3 or newer |

The Linux and macOS files appear only if they were built and started without a fault.

The files are **not signed**, so Windows and macOS show a warning. [docs/INSTALL.md](docs/INSTALL.md) explains what to press and how to check that your download is genuine.

## First steps

1. Press **Try the sample lease** to look around. The people in it are invented.
2. Go back to the start page and press **Check what a PDF hides** for a file you are about to send.
3. Press **Ctrl+K** to search every command, or **F1** for all shortcuts.

The [user guide](docs/USER_GUIDE.md) covers everything else.

## What works where

| | Windows | Linux | macOS |
|---|---|---|---|
| How it was tested | Used by hand, and automatic tests | Built and started by machine, not tried by a person | Built and started by machine, not tried by a person |
| Compare, check, redact, read, comment, sign, organise, edit, batch | Yes | Yes | Yes |
| Words in scans and pictures | Yes, with the languages installed in Windows | Planned. Such pages are named | Planned. Such pages are named |
| Making scans searchable | Yes | Planned | Planned |
| Printing | Yes | Planned | Planned |
| Window layouts on the maximise button | Yes | Not possible | Not needed |

## What it cannot promise

- Only what you mark is removed. Read the copy before you send it.
- Text recognition can miss words. The pages to look at are named.
- The width of a black bar can hint at the length of a name.
- A placed signature is a picture, not a certificate.
- Nobody outside the project has audited it. See [SECURITY.md](SECURITY.md).

## Privacy

Paperwright makes no network requests and has no telemetry. Your documents stay where they are. [docs/PRIVACY.md](docs/PRIVACY.md) lists what is stored and where.

## Build it yourself

You need Node.js 22, pnpm, Rust 1.90 or newer and the [system libraries for Tauri](https://v2.tauri.app/start/prerequisites/).

```sh
git clone https://github.com/fabwaseem/paperwright.git
cd paperwright
pnpm install
pnpm tauri build
```

The build downloads the PDF engine, PDFium, from a pinned address and checks its hash. More in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Speed is measured in [docs/PERFORMANCE.md](docs/PERFORMANCE.md).

## Help and contributing

Questions: [docs/FAQ.md](docs/FAQ.md) and [SUPPORT.md](SUPPORT.md). Security problems: [SECURITY.md](SECURITY.md). Changes are welcome, and [CONTRIBUTING.md](CONTRIBUTING.md) says how. Trying it on Linux or a Mac and saying what happened would help most.

## Licence and author

Made by [Waseem Anjum](https://fabwaseem.com/). Copyright (C) 2026 Waseem Anjum.

Free software under the [GNU Affero General Public License, version 3 only](LICENSE). It comes without any warranty. The parts it is built with keep their own licences, listed in [THIRD-PARTY.md](THIRD-PARTY.md).
