# Development

## What you need

- Node.js 22 or newer and [pnpm](https://pnpm.io/)
- Rust 1.90 or newer
- The [system libraries for Tauri](https://v2.tauri.app/start/prerequisites/)

```sh
pnpm install
pnpm pdfium       # fetches the PDF engine for your system and checks its hash
pnpm tauri dev
```

`pnpm tauri dev` and `pnpm tauri build` run `pnpm pdfium` themselves. Run it by hand before the first `cargo test`.

## Checks

| Command | Does |
|---|---|
| `pnpm lint`, `pnpm typecheck`, `pnpm test` | Biome, TypeScript and the tests of the interface |
| `pnpm headers` | Every source file has its licence header. `node tools/headers.mjs --fix` adds it |
| `cargo clippy --all-targets -- -D warnings` | In `src-tauri` |
| `cargo test` | In `src-tauri`. `printing` runs on Windows only and prints to Microsoft Print to PDF, never to paper |
| `pnpm notices` | Rebuilds `THIRD-PARTY.md` from the real dependencies of all three systems. Needs Python |

## Testing the real app (Windows)

The end-to-end tests drive the running program through the debugging port of WebView2 and read the saved files back with MuPDF. They need Python with `pymupdf`, `pypdf`, `reportlab` and `pillow`.

```powershell
python tools/make_fixtures.py   # once, for the 1,000-page file in .fixtures
pnpm dev                        # in one window
pwsh tools/e2e.ps1              # in another
```

| Script | Does |
|---|---|
| `python -W ignore tools/check_redaction.py` | Reads the files that `cargo test` redacted with two libraries the program does not use |
| `pwsh tools/crash.ps1` | Ends the running development app without warning and checks that unsaved work comes back |
| `pwsh tools/measure.ps1` | Start time and idle memory of the release build |
| `node tools/look.mjs tools/speed.js` | Times the heavy jobs, after `python tools/speed_files.py .fixtures/speed` |
| `node tools/shots.mjs light` | Captures every screen into `.fixtures/shots`. The pictures in these documents are chosen from there |

`PAPERWRIGHT_DATA_DIR` points the program at another data folder. Development builds also read pretend printers from `standin-printers.json` in that folder, to test offline and failing ones. Release builds do not contain that code.

## Test files

Every PDF in `src-tauri/tests/fixtures` and the sample lease are made by `tools/make_fixtures.py`, with Noto Sans. All names and numbers in them are invented.

## PDFium

`tools/pdfium.mjs` holds the pinned version and one SHA-256 hash for each system. The files come from [bblanchon/pdfium-binaries](https://github.com/bblanchon/pdfium-binaries), without V8 and XFA. To take a newer one, change the release and the three hashes, then run all tests.
