# Speed

Release build, 24 December 2026, on the build PC. Two other compilers were running and the processor was at 35% at the end. Files are made up by `tools/speed_files.py`; the measuring scripts are `tools/measure.ps1` and `tools/speed.js`. One run each, so small differences mean nothing.

| What | Aim | Measured |
|---|---|---|
| First start ever, until the window appears | 2 s | 1.0 s |
| Later starts | 1 s | 0.34 to 0.55 s |
| Idle memory, app and web view together | 150 MB | 90 MB |
| Open 1,000 pages, engine only | 0.1 s | 0.02 s |
| Compare 300 with 302 pages, 120,000 words each | 5 s | 0.8 s |
| Check 1,000 pages before sending | 30 s, with progress and Stop | 10 s |
| Look through 50 files, 10 of them scans | 60 s | 10 s |
| Redact 50 files and read every copy again | 60 s | 8.5 s |
| First sign of progress in these jobs | 0.1 s | 0.01 s |

Measured in the slower development build only, by the app tests on a busy PC: scrolling 1,000 pages takes 8 ms a frame in the middle case and 28 to 43 ms at the 95th percentile (aim 40 ms), and searching all of them takes 4 to 5 s, with hits shown as they come.

The slowest real job was redacting many files. In the same optimised development build it went from 119 s to 17 s, and looking through them from 57 s to 19 s, by working on several files at once and reading an unchanged picture only once. Memory during these heavy jobs was not measured.
