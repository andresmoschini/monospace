---
name: monospace-diagrams
description:
  Draw ASCII and Unicode diagrams with monospace-cli. Use when the user wants a terminal or text
  diagram, a flowchart, an architecture sketch, or a diagram that lives in a Markdown file and diffs
  in git.
---

# Drawing with Monospace

Monospace renders a JSON description into a fixed-size text diagram. Every shape carries explicit
coordinates and every cell is decided by the description, so the output does not depend on a layout
engine or on the terminal size. The renderer is deterministic: the same file always draws the same
picture.

## Install

```sh
cargo install monospace-cli --locked
```

## Draw something

Write a file, then render it:

```sh
monospace-cli diagram.json --size 60x20
```

Use `--origin <x>,<y>` when the diagram does not start at `(0, 0)`. Always pass `--size`: without it
the binary falls back to `50x17`, and a picture that changes with a default is not reproducible.

The command prints the picture and nothing else, so redirect it into a Markdown fence directly:

````sh
{ printf '```text\n'; monospace-cli diagram.json --size 60x20; printf '```\n'; } >> README.md
````

## The format

The envelope has two required fields. `next_id` is a nonzero ordinal greater than every `id`;
`shapes` is an ordered array where the last entry is front-most.

```json
{
  "next_id": 4,
  "shapes": [
    {
      "kind": "box",
      "id": 1,
      "at": { "x": 1, "y": 1 },
      "size": { "width": 14, "height": 3 },
      "stroke": "light",
      "text": "Client"
    },
    {
      "kind": "box",
      "id": 2,
      "at": { "x": 27, "y": 1 },
      "size": { "width": 14, "height": 3 },
      "stroke": "light",
      "text": "API"
    },
    {
      "kind": "connector",
      "id": 3,
      "from": {
        "at": { "kind": "reference", "shape": 1, "anchor": "right" },
        "terminal": { "kind": "arm" }
      },
      "to": {
        "at": { "kind": "reference", "shape": 2, "anchor": "left" },
        "terminal": { "kind": "symbol", "style": "solid" }
      },
      "stroke": "light"
    }
  ]
}
```

A **box** takes `at`, `size`, `stroke`, optional `fill` (one glyph) and optional `text` (lines split
on `\n`, centered in the box). Its interior needs room: keep the longest line two cells narrower
than the width, and never draw one smaller than `2x2`.

A **line** takes `at` (its left or top end), `len`, `orientation` (`horizontal` or `vertical`) and
`stroke`.

A **connector** takes `from`, `to` and `stroke`. An endpoint is either:

- a point that says how it leaves:
  `{ "at": { "kind": "point", "x": 7, "y": 2 }, "leaving": "right", "terminal": { "kind": "glyph", "glyph": "◄" } }`
- a reference to a box or line, which derives the direction and must **not** carry `leaving`:
  `{ "at": { "kind": "reference", "shape": 1, "anchor": "right" }, "terminal": { "kind": "arm" } }`

`anchor` is `top`, `right`, `bottom` or `left`. `terminal` is `{ "kind": "arm" }`, a `glyph`, or
`{ "kind": "symbol", "style": "solid" }`.

Strokes: `ascii`, `light`, `double`, `heavy`, `light-round`, `light-double`, `light-heavy`,
`light-round-double`, `light-round-heavy`.

Symbol styles: `solid`, `outline`, `solid-pointer`, `small-solid`, `small-outline`, `arrow`,
`ascii`.

## Check before handing the picture back

- The window is a crop: a shape outside it is silently absent. Widen the window or move the shape
  in, and say which one you chose.
- A reference to a shape that is not in the file, or to an anchor that shape cannot answer, makes
  the whole connector silently absent — not an error.
- An unknown stroke or symbol style draws blank cells rather than failing.
- `next_id: 0`, an `id` of `0`, a `leaving` on a reference, or a missing `leaving` on a point is a
  refused description. The message names the field.
- JSON is strict: no comments and no trailing commas.

Render the file and read the output before presenting it. If a box or connector is missing, fix the
coordinates; do not widen the window to hide the mistake.

## Reference

The full guide is at <https://github.com/andresmoschini/monospace/blob/main/docs/ai-agents.md>. The
format's source of truth is `crates/monospace-description` in that repository.
