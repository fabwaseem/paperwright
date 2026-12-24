# Paperwright design

**Scene.** A letting agent or office manager at a desk in daylight, two or three PDFs open, a phone ringing. They need to find a page, mark it, sign it, black something out, and be sure it worked. The app is a bookbinder's bench: a cool stone surface, tools within reach, and the paper as the only bright thing on it.

**Mode.** Operate. Familiar controls, dense, quiet. Personality lives in how sheets behave, not in decoration.

## Colour

Neutrals are stone: grey with a trace of green. White is reserved for pages. No panel, field or menu is ever pure white in the light theme, so the document always reads as the brightest object.

| Token | Light | Dark | Use |
|---|---|---|---|
| `bench` | `oklch(0.80 0.008 175)` | `oklch(0.195 0.008 175)` | Surface under the pages |
| `chrome` | `oklch(0.905 0.006 175)` | `oklch(0.245 0.009 175)` | Title bar, toolbar, panels |
| `raised` | `oklch(0.945 0.005 175)` | `oklch(0.29 0.01 175)` | Fields, menus, dialogs |
| `edge` | `oklch(0.79 0.009 175)` | `oklch(0.355 0.011 175)` | 1 px rules |
| `ink` | `oklch(0.235 0.018 170)` | `oklch(0.925 0.006 170)` | Text |
| `ink-2` | `oklch(0.41 0.016 170)` | `oklch(0.745 0.011 170)` | Secondary text |
| `bind` | `oklch(0.385 0.068 165)` | `oklch(0.72 0.095 165)` | Binding green: primary action, selection, focus |
| `brass` | `oklch(0.52 0.095 72)` | `oklch(0.79 0.11 78)` | Warnings and points to raise |
| `cut` | `oklch(0.47 0.155 28)` | `oklch(0.73 0.14 28)` | Destructive actions and errors |

The dark theme is not an inversion: the bench drops darkest, chrome sits above it, and pages stay white because paper does.

## Type

**Libre Franklin** (OFL, bundled). Franklin Gothic was the jobbing printer's workhorse; it stays clear at 12 px and has tabular figures. One family throughout. Sizes 11, 12, 13, 15, 20. Body is 13. Page numbers, sizes and counts use tabular figures. Signature samples use the three handwriting faces the PDF engine draws with, so the preview is the result.

## Space, shape and depth

- 4 px grid. Controls 28 px, toolbar controls 30 px, list rows 28 to 32 px.
- Radius: 4 px controls, 6 px menus and dialogs, 1 px sheets. Paper has corners.
- Rules separate panels. Shadows belong to paper and to things that float; nothing else casts one.

## Signature: sheets

In Organise, thumbnails are physical sheets.

- At rest each lies very slightly out of true (under 0.7 degrees, fixed per page), as loose sheets do. Selected sheets straighten.
- Picking up lifts the sheet: it rises, its shadow deepens. Several selected sheets gather into one fanned stack with a count.
- The row parts to show the gap where the stack will land. Dropping settles it in 180 ms.
- Turning a page rotates the sheet itself.

With reduced motion, sheets lie straight and move without animation.

## Motion

120 to 200 ms, `cubic-bezier(0.2, 0.8, 0.2, 1)`. Used for sheets, panel and menu entry, and toasts. Page changes, zoom, tool switches and anything driven by a held key never animate.

## Layout

Title bar with document tabs (36), mode bar (40), a tray of tools for the current mode (36, absent when reading), then left panel, bench, right panel. Both panels resize. The right panel always answers one question: what can I do with what I have selected?

## Voice

Plain and exact. Buttons name the act: "Save redacted copy", not "Submit". Errors say what happened and what to do next. A placed signature is always called a visual signature, never a certificate.
