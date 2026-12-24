# Roadmap

Plans, not promises, and without dates.

## Missing on Linux and macOS

- **Printing.** Windows printing is written against its own interface. The other systems need one built on CUPS.
- **Text recognition in scans.** It uses the engine that is part of Windows. macOS has its own, and Linux needs one that comes with the app.
- **A person trying it.** The builds are only started by machine. Reports from real use are welcome.

## Wanted everywhere

- Signed installers. This needs yearly certificates, so it depends on money.
- An update check that you start yourself.
- A test with real screen readers.
- Running PDFium in a process of its own, so that a flaw in it is contained.
- A replacement for `ttf-parser`, which reads fonts and is no longer maintained.
- Searching inside pictures from "Find and mark", as "Redact many files" already does.

## Not planned

- Accounts, cloud storage, telemetry or advertising.
- Certificate-based signatures. A placed signature is a picture and is always called that.
- XFA forms and scripts inside forms.
- Editing that reflows a whole paragraph. Lines are edited one at a time.
