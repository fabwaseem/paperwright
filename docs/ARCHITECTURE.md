# Architecture

Paperwright is a [Tauri 2](https://v2.tauri.app/) app: a Rust program that owns the documents, and a window written in React that shows them.

```
src/                 the window
  app/               state, commands and shortcuts
  features/          one folder for each part of the screen
  lib/ipc.ts         every call into Rust, typed
src-tauri/src/
  commands/          thin entry points: check the arguments, hand over
  engine/            open documents, drawing, long jobs, comparison, check, rescue
  core/              the PDF work itself, without threads or windows
  platform/          everything that differs between systems
  db/                settings, recent files, signatures, notes on comparisons
```

## Two libraries, two jobs

- [lopdf](https://github.com/J-F-Liu/lopdf) reads and writes the structure of a file. Every change goes through it.
- [PDFium](https://pdfium.googlesource.com/pdfium/) draws pages and reads their text. It never writes.

So what one library wrote, the other checks. PDFium is not safe to use from several threads, so one thread owns it and takes jobs from a queue. What you are looking at goes first.

Page pictures travel to the window over a private `page:` address as plain bitmaps, which is faster than packing them.

## An edit

`Sessions::edit` clones the document, changes the clone, writes it to memory and lets PDFium open it. Only then does it replace the old state, so a failed edit changes nothing. Undo keeps the objects that differ.

Saving writes a temporary file beside the target, reads it back, checks it and swaps it in with one step.

## Redaction

`core/redact.rs` walks through the drawing instructions of a page, removes the letters under each mark and overwrites the pixels of pictures. What it cannot take apart with certainty becomes a picture of the page with the marks burned in. Comments, field values, history, attachments and scripts under or around the marks go too. The result is then opened by both libraries, which look for text under every mark and check that each area is black.

`engine/many.rs` does this for many files and then runs the same search on each copy again.

## Comparison

`engine/compare.rs` compares words, not lines. It leaves out running heads and page numbers, finds moved clauses, and sorts each change by whether it touches an amount, a date or a limiting word. Pages whose text kept its place are also compared as pictures. Pages that are pictures and gave no words are named.

## Systems

`platform/mod.rs` has one trait for printing and one for text recognition. Windows has both. Elsewhere `platform/missing.rs` answers that they are missing, and `ABLE` tells the window not to offer them. The settings that differ are in `tauri.windows.conf.json`, `tauri.linux.conf.json` and `tauri.macos.conf.json`.

On Windows, `platform/snap.rs` lays a small native window over the drawn maximise button, because Windows offers its window layouts only over a real one.

## The window's rights

`src-tauri/capabilities/main.json` allows window controls, events and the file pickers. The window has no file, program or network access. Every path is checked in Rust.
