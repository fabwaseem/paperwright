# Privacy

Paperwright makes no network requests. It has no telemetry, no accounts and no update check. The Windows installer may download the WebView2 runtime from Microsoft if your PC lacks it.

A web page opens in your browser only when you press a link: one in a document, the author's site, the licence or the source code.

## Your documents

They stay where you keep them. Text recognition, comparison and redaction all happen on your computer. Passwords for PDFs stay in memory and are never written down.

## What it stores

| What | Where in the data folder |
|---|---|
| Settings, recent files with the page you were on, saved signature pictures, and your notes on comparisons | `paperwright.db` |
| Copies of unsaved work, until you save or close the document | `recovery` |
| Messages of the current run, for finding faults | `paperwright.log` |

| System | Data folder |
|---|---|
| Windows | `%APPDATA%\com.paperwright.desktop` |
| Linux | `~/.local/share/com.paperwright.desktop` |
| macOS | `~/Library/Application Support/com.paperwright.desktop` |

The web view keeps its own cache in the system's usual place for this program. Nothing is encrypted, except that a copy of unsaved work keeps its document's password. Anyone who can read your user folder can read the rest.

## Your control

- Settings shows the folder and exports settings, recent files and signatures as JSON.
- **Keep unsaved work** can be switched off.
- Recent files and saved signatures can be removed one by one.
- Delete the folder above to remove everything. Uninstalling leaves it in place.

A record of a redaction holds file names, page numbers and fingerprints. It does not repeat the removed words.
