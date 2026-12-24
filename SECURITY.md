# Security

## Reporting a problem

Please report it privately with [GitHub's form](https://github.com/fabwaseem/paperwright/security/advisories/new), not in a public issue. Say what an attacker could do, how to repeat it, and which version and system you used. Use an invented document, never a real one.

Paperwright is looked after by one person in spare time, so there is no promised response time. You will be named in the fix if you wish.

Especially interesting:

- a way to find text or pixels again that a redacted copy should no longer hold
- something hidden in a PDF that the check misses, or a change that the comparison misses
- a file that crashes the program, makes it run code or makes it contact a server

## Supported versions

Only the newest release gets fixes.

## Threats that were considered

Nobody outside the project has audited Paperwright.

| Threat | What stands in the way |
|---|---|
| A hostile PDF | Rust reads the structure. PDFium, built without scripts and XFA, draws it. Unpacked streams stop at 512 MB and pictures at 40 million pixels. Scripts never run and nothing is fetched |
| Text, file names, links or comments aimed at the window | The window inserts text only and may run only its own scripts. Links open in your browser, only when clicked, and only web and mail addresses |
| The window asks for more than it should | It has no file, program or network access of its own. Rust checks the shape and type of every path and the limits of every document. It can still name any file path that you could open yourself |
| Someone takes a redacted copy apart | Text and pixels are removed, not covered. The file is written anew without its history, then read again by two separate readers |
| A quiet edit in a new version of a contract | Every changed word is listed. Pages are also compared as pictures where the text did not move. Pages that could not be read are named |

`src-tauri/tests/attacks.rs` opens 13 files built to exhaust the program and 120 damaged copies of real ones.

## Known limits

- PDFium is a large C++ library and runs inside the program's own process. A flaw in it could be used by a hostile file. Taking its newest version is the defence.
- Text recognition misses words. Pages read from pictures are named so that you can look at them.
- The width of a black bar can hint at the length of a name.
- The check finds what cannot be seen on the page. It cannot know what your reader should not see.
- Copies of unsaved work, recent file names and saved signature pictures lie in your user folder, not encrypted. Someone who controls your account can read them.
- The installers are not signed.
