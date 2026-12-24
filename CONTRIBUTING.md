# Contributing

Thank you for looking. Small, focused changes are the easiest to accept.

## Before you start

- For a bug, open an issue with the steps, or send a fix with a test that failed before it.
- For a new feature, open an issue first, so that nobody works for nothing.
- For a security problem, follow [SECURITY.md](SECURITY.md) instead.

## Set up

[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) has the tools and commands. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) shows where things are, and [DESIGN.md](DESIGN.md) how it should look and sound.

## Rules that do not bend

People trust this program with their papers, so these hold for every change:

1. A file on disk is replaced only after its new version has been written, opened again and checked.
2. Redaction removes. It never only covers. When the program is not certain, the page becomes a picture of itself.
3. Nothing is called clean, equal or done unless it was looked at. What could not be read is named.
4. No network requests, no telemetry.
5. Nothing is fetched or run because a PDF asks for it.
6. A button that cannot work on a system is not shown there.
7. Tests, samples and pictures use invented people and numbers.

A change to redaction, to the check or to the comparison needs a test that tries to make it miss something.

## Pull requests

- Run the checks listed in the pull request template.
- Say which systems you tried it on, and which you did not.
- New source files need the licence header. `node tools/headers.mjs --fix` adds it.
- After changing a dependency, run `pnpm notices`. New parts must be compatible with AGPL-3.0.
- Write texts for the window in plain words: say what happened and what to do next.

Your contribution is licensed under [AGPL-3.0-only](LICENSE), like the rest of the project. You keep your copyright.

Please follow the [code of conduct](CODE_OF_CONDUCT.md).
