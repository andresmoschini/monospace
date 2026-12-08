# Driving Monospace from an agent

`monospace-cli` turns a JSON description into a fixed-size text diagram and prints only the picture.
There is no layout engine and no hidden state: every shape carries its own cells, so the same
description always draws the same output. That is what makes it usable from an LLM or an agent that
cannot see the terminal — the model chooses coordinates instead of asking a renderer to choose them.

This page is the working guide. The format itself is owned by
[`crates/monospace-description`](../crates/monospace-description/src/lib.rs), and the rules behind
the shapes are in [`docs/diagram-model.md`](diagram-model.md).

## Install and check the binary

```sh
cargo install monospace-cli --locked
monospace-cli --symbols
```

`--symbols` prints one row per symbol style the catalog holds. It reads no file and draws nothing,
so it is a cheap way to confirm the install.

## The loop

1. **Choose a window.** A width and a height in cells, for example `60x20`.
2. **Write the description.** One JSON object with `next_id` and `shapes`.
3. **Render it.** `monospace-cli diagram.json --size 60x20`.
4. **Read the output and adjust.** Shapes outside the window are simply not drawn, so a missing box
   is usually a coordinate mistake rather than a parse error.

A path prints one picture and nothing else: no caption, no demonstration, no trailing prose. The
text on stdout can be captured verbatim and written into a Markdown fence.

```sh
monospace-cli diagram.json --size 60x20
monospace-cli diagram.json --size 60x20 --origin 0,0
```

Exit status is `0` on success. A missing file, a malformed description or an invalid flag prints the
reason to stderr and exits `1`.

## The format

The envelope has two required fields:

```json
{
  "next_id": 3,
  "shapes": []
}
```

- **`next_id`** is the ordinal the next shape added would take. It must be greater than zero. For a
  static description, any number greater than every `id` in the file is correct.
- **`shapes`** is an ordered array. The **last entry is front-most** and decides a shared cell
  before the entries behind it. That order is the only z-order there is.

Each entry carries a `kind` (`box`, `line` or `connector`), an `id` greater than zero, and a
`stroke`. Identities are not required to be unique, but a duplicate makes the later shape
unreachable by `id`, so keep them unique.

There is no `canvas` field. The window belongs to the caller, not to the file.

### A complete example

```json
{
  "next_id": 4,
  "shapes": [
    {
      "kind": "box",
      "id": 1,
      "at": { "x": 1, "y": 2 },
      "size": { "width": 14, "height": 3 },
      "stroke": "light",
      "text": "Client"
    },
    {
      "kind": "box",
      "id": 2,
      "at": { "x": 27, "y": 2 },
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

Rendered with `monospace-cli diagram.json --size 44x7` this draws two boxes and an arrow between
them.

### Boxes

```json
{
  "kind": "box",
  "id": 1,
  "at": { "x": 0, "y": 0 },
  "size": { "width": 12, "height": 3 },
  "stroke": "light",
  "fill": "░",
  "text": "First line\nSecond line"
}
```

- `at` is the top-left cell, and `size` is in cells. A box narrower than 2 or shorter than 2 draws
  nothing, so `12x3` is the smallest useful box with a label.
- `fill` is optional and must be exactly one glyph; it fills the interior.
- `text` is optional. Lines are split on `\n`, any other control character is refused, and the block
  is centered in the box's interior. Keep the longest line at least two cells narrower than the box.

### Lines

```json
{
  "kind": "line",
  "id": 2,
  "at": { "x": 0, "y": 5 },
  "len": 9,
  "orientation": "horizontal",
  "stroke": "light"
}
```

`at` is the left end of a horizontal line and the top end of a vertical one. `orientation` is
`horizontal` or `vertical`, and `len` is the number of cells the line occupies.

### Connectors

A connector has a `from` and a `to` endpoint and routes an orthogonal path between them. Each
endpoint is one of two forms.

**An absolute point** must say which way it leaves:

```json
{
  "at": { "kind": "point", "x": 7, "y": 1 },
  "leaving": "right",
  "terminal": { "kind": "glyph", "glyph": "◄" }
}
```

**A reference to another shape** attaches the endpoint to one side of it and derives the direction
from that side. It must **not** carry `leaving`:

```json
{
  "at": { "kind": "reference", "shape": 1, "anchor": "right" },
  "terminal": { "kind": "arm" }
}
```

- `anchor` is `top`, `right`, `bottom` or `left`.
- `offset` is an optional `{ "dx": 0, "dy": 0 }` in screen axes; `out` is an optional distance in
  the anchor's own direction. Both are optional and absent means zero.
- The referenced shape must be a box or a line. A connector answers no anchor, so a reference to one
  resolves to nothing.
- A reference that does not resolve, or an anchor that shape does not answer, makes the **connector
  not drawn** — it is not an error and the run still succeeds. That silence is the first thing to
  suspect when an arrow is missing.

Every endpoint needs a `terminal`:

| Terminal                                 | What it draws                                   |
| ---------------------------------------- | ----------------------------------------------- |
| `{ "kind": "arm" }`                      | A bare arm that joins the border it lands on    |
| `{ "kind": "glyph", "glyph": "▲" }`      | One glyph, exactly one grapheme                 |
| `{ "kind": "symbol", "style": "solid" }` | A head for the direction the endpoint leaves in |

### Strokes and symbol styles

The stroke names the renderer ships are `ascii`, `light`, `double`, `heavy`, `light-round`,
`light-double`, `light-heavy`, `light-round-double` and `light-round-heavy`. The same name draws a
box, a line, a connector and the junctions where they meet.

The symbol styles are `solid`, `outline`, `solid-pointer`, `small-solid`, `small-outline`, `arrow`
and `ascii`. A `symbol` terminal draws the head for the direction the endpoint leaves in, so the
style chooses its look and not its shape; there is no field that picks a diamond or a circle for a
connector head. The four pointer styles answer only the four directions, and a style that does not
answer a pair draws a space.

An unknown stroke or style is not refused: the cells it would draw come out blank. Check the
spelling against those two lists before looking for a bug in the geometry.

## The window

`--size <width>x<height>` and `--origin <x>,<y>` name the window, and both are optional. Given a
path, the binary draws into `50x17` at `(0, 0)` when neither is given; **pass `--size` anyway**, so
the picture does not change when that default does. An origin may be negative.

The window is a crop, not a canvas: a shape outside it is not drawn, and the run still succeeds. If
a picture looks truncated, widen the window or move the shapes in, and make that choice explicitly
rather than accepting whichever part happened to fit.

## Mistakes worth checking first

- `next_id: 0` or an `id` of `0` is a data error: identities are nonzero ordinals.
- A `leaving` on a reference endpoint is refused; a missing `leaving` on a point is refused.
- A box with a label longer than its interior silently overflows or clips. Size the box after the
  text, not before.
- A connector attached to a shape that is not in `shapes` is silently absent.
- A duplicate `id` leaves the second entry unreachable.
- JSON is strict: no comments and no trailing commas.

## A prompt that works

> You are drawing with Monospace. Emit one JSON object with `next_id` and an ordered `shapes` array.
> Use only `box`, `line` and `connector`; put labels in a box's `text`; attach connectors with
> `reference` endpoints and `arm` or `symbol` terminals. Target a 60×20 window. After writing the
> file, run `monospace-cli diagram.json --size 60x20` and check that every box and connector is
> visible in the output. Fix coordinates rather than widening the window.

Give the agent the example above and this page, and it has the whole format: there is nothing else
to configure and no hidden layout to predict.
