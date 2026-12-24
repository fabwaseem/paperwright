# Questions and answers

**Is anything uploaded?**
No. The program makes no network requests. [PRIVACY.md](PRIVACY.md) lists what it stores.

**What does it cost?**
Nothing. There are no paid parts. It is free software under the AGPL, version 3.

**Can I rely on the redaction?**
Text and pixels under a mark are removed, and the saved copy is opened again and searched before you are told it is done. Two things stay your job: marking everything that has to go, and reading the copy before you send it. Text recognition can miss a word in a scan. The program names the pages to look at. Nobody outside the project has audited it.

**Why did a page become a picture?**
The program could not take that page apart with certainty, so it replaced it with a picture of itself with the marks burned in. Its text can no longer be selected.

**The comparison says "no change found in what could be read". What does that mean?**
Some pages are pictures and gave no words. They are compared as pictures where possible. Compare them yourself too.

**Is a placed signature legally binding?**
It is a picture of your name, not a certificate-based signature. Whether that is enough depends on your country and the document.

**Why can I not print on Linux or macOS?**
Printing is written for Windows only so far. Save the PDF and print it from another program. See the [roadmap](../ROADMAP.md).

**Why does it not read my scans on Linux or macOS?**
Text recognition uses the engine that is part of Windows. Elsewhere, pages that are pictures are named so that you can read them yourself.

**I edited a line and it says a letter is missing.**
PDFs often carry only the letters they use. The program says which one the font lacks and offers a similar font.

**A PDF refuses changes.**
Its author set limits. Open it with the owner password to change it.

**Windows or macOS warns me about the program.**
The files are not signed. [INSTALL.md](INSTALL.md) explains the warning and how to check your download.
