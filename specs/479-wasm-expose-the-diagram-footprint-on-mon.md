---
status: implemented
decided: "#481"
implemented: "#481"
date: 2026-12-15
---

# Expose the diagram footprint on the session

## Why now

monospace-studio's spec 0009 (merged there 2026-12-15) sizes its render window to the screen and
re-renders it at the scroll origin, and it names this issue as its blocker: the scrollable extent
must come from the session footprint, and the pinned `monospace-wasm` release must carry it before
0009 is implemented. The terminal editor can already do this internally — it measures the drawing
and clamps its scroll origin to the measurement — but the wasm facade exposes no equivalent:
`MonospaceSession::render(window)` answers for a window the caller chose in advance, so a consumer
that has not rendered yet does not know how far the diagram reaches, which is precisely what it
needs before it can choose the window, size its scrollable content, or render the whole diagram for
copy or plain-text export over its tight bounding box.

This lands together with #464 on one branch and in one pull request, by the maintainer's choice of
2026-12-15: the two changes live in the same crate and files, both ship in v0.1.10, and #464 holds
at the JavaScript boundary the `null` promise this spec's empty-diagram answer relies on. The
companion spec is `specs/464-wasm-owners-answers-undefined-where-the.md`, on this same branch.

## Scope

### In

- `MonospaceSession::footprint()` on the session surface, answering the footprint of the diagram
  that stands now.
- `footprintDescription(description)` beside `renderDescription`, the stateless counterpart
  answering the same footprint for a description object. The session method is the consumer's
  requirement and lands first in the implementation order; the stateless one shares its helper.
- The footprint's spelling in the facade: `{ min: { x, y }, max: { x, y } }`, or `null` when nothing
  was stamped.
- Native tests in `monospace-wasm` for every rule below, and assertions in
  `crates/monospace-wasm/example.ts` exercising both surfaces at runtime — the example is
  typechecked against the facade by the gate's `types` step and executed against the packaged module
  by the release smoke test, so the facade's promise is held where a JavaScript caller reads it.

### Out

- A public `Diagram::footprint()` in `monospace-diagram`. The measurement is spelled once,
  privately, in this crate; extracting it into the diagram crate is filed as #480 and lands after
  this change, as a structural change of its own.
- Estimating the extent on the client from `describe()`, and any render-everything or cell-grid
  render. With the footprint in hand the consumer renders its visible window, or the whole extent,
  through the existing `render(window)`.
- Caching a footprint on the session or the diagram. Each call measures the diagram that stands now,
  as the terminal editor measures per frame.
- Any change to `monospace-core`, `monospace-diagram`, `monospace-editing` or
  `monospace-description` — their semantics already answer this, and their tests pass unchanged.
- Cutting v0.1.10, and bumping studio's pinned tarball. Both are separate changes after this one
  merges: the release first (the tag names a commit on `main`, never this branch), then studio's
  spec 0009 implementation on the new pin.

## The decision

**D1 — the footprint is measured by a drawing traversal, not estimated from the description.**

**Answer:** one traversal of the diagram into an empty window, through a `FootprintSink`, keeping
the sink's answer — the smallest and largest coordinates stamped. **Why not** derive the extent from
`describe()`: a connector's route is not bounded by the rectangle its endpoints span, because
routing avoids obstacles, so stamped route cells can lie outside every declared extent and an
estimate would clip or strand them. The footprint is a property of the drawing pass, and only the
drawing pass can answer it — the two internal callers that already rely on exactly that (the
terminal editor's measure and the CLI's tight-box text export) are the precedent. **Why not** read
the extent back from a rendered picture's owners: that is the intersection with a window the caller
had to choose first, which is the question being asked. **Answered by** the maintainer, in #479.

**D2 — the session method first, and a stateless counterpart beside `renderDescription`.**

**Answer:** both surfaces, sharing one private helper that answers a diagram's footprint, the way
`render_diagram` already serves both `renderDescription` and `session.render`. **Why not** the
session alone: the facade already carries the render duality, and a stateless caller should not have
to open a session (and hold its history semantics) just to measure an object it already has; the
marginal surface is one function and its facade line over a helper that exists either way. **Why
not** the stateless one alone: studio's spec 0009 is built on the session — it re-asks the footprint
whenever a picture is rendered from a changed session — so the session method is the requirement,
and it is implemented and tested first. **Answered by** the maintainer, in the conversation that
opened this branch (2026-12-15): the stateless counterpart included because it is not difficult, the
session keeping priority.

**D3 — the measurement lives privately in this crate for now; the diagram crate gains no method in
this change.**

**Answer:** a private helper in `monospace-wasm` spells the empty-window protocol once for both
surfaces. **Why not** add `Diagram::footprint()` to `monospace-diagram` here: that widens a portable
crate's public surface inside a consumer-driven feature change, mixes a structural extraction with
new behavior, and the wasm boundary's own rule is that it holds no domain logic of its own beyond
conversions — a private measurement helper over public `draw` and `FootprintSink` calls is that rule
applied. The extraction is worthwhile (the protocol is currently spelled at four call sites) and is
filed as #480 to land after this change. **Answered by** the maintainer, 2026-12-15.

**D4 — two positions spelled `{ min, max }`, and `null` — never `undefined` — for the empty
diagram.**

**Answer:** the facade declares `Footprint | null` with `min` and `max` as
`{ x: number, y: number }`, mirroring the core `Footprint`/`Pos` spellings. **Why not** an origin
plus a size, or derived width and height: a span can be 65536 cells (`i16::MIN..=i16::MAX`), which
no `Window` width holds, and the model already settled two positions over origin-and-size for
exactly that reason (see _The buffer_ in [`docs/model.md`](../docs/model.md), cited by name rather
than restated). **Why not** `undefined` for nothing stamped: the facade already promises `null` for
an untouched owner and for an id a call has none of, and #464 holds that promise at the JavaScript
boundary — the empty footprint is the same case. The facade comment says the span can exceed every
`Window`, as the core's own documentation of `Footprint` already does. **Answered by** the
maintainer, in #479.

**D5 — one branch and one pull request for #479 and #464, with both spec files landing in it.**

**Answer:** this branch, both specs committed here as `draft` with their decisions already answered,
the implementation on top, and the specs moved to `implemented` naming this pull request as both the
agreement and the implementation when the pull request opens. **Why not** the usual
one-issue-one-branch-one-pull-request, or a deciding stage first: the maintainer chose the combined
form for this pair on 2026-12-15 because the changes share the crate's boundary files, ship together
in v0.1.10, and #464's boundary-held `null` is evidence the footprint's `null` answer stands on. The
deviation is recorded here and in the pull request body rather than made silently. **Answered by**
the maintainer, 2026-12-15.

## Model slice

Implements, without amending: _The buffer_ in [`docs/model.md`](../docs/model.md) — `FootprintSink`
accumulates every stamp's position before the buffer decides whether it holds the cell, and
`Footprint` is its answer — and the matching account in
[`docs/diagram-model.md`](../docs/diagram-model.md), where the footprint of a drawing is the union
of its stamps and a position nobody owns was still reached. No rule is added: the wasm boundary
exposes an answer the model already defines, through public calls only, so no portable crate's
surface or tests change.

## Public surface

Signatures only; the DTOs behind them stay private to this crate, as every other boundary type does
today.

```ts
export interface Footprint {
  min: { x: number; y: number };
  max: { x: number; y: number };
}

export declare function footprintDescription(description: Description): Footprint | null;

export class MonospaceSession {
  footprint(): Footprint | null;
  // open, perform, add, undo, redo, canUndo, canRedo, serialize, describe, render: unchanged
}
```

`footprint()` answers `null` for an empty diagram. A footprint's span can be 65536 cells, which no
`WindowRect` holds; viewport consumers are unaffected, and the facade comment says so.
`footprintDescription` throws, naming the field, on the same malformed descriptions
`renderDescription` refuses, because both deserialize the same DTO.

## Behavior

1. An empty diagram answers `null` on both surfaces: `session.footprint()` and
   `footprintDescription({ next_id: 1, shapes: [] })` are both `null` — and, at the JavaScript
   boundary, `null` itself, not `undefined` (held with #464).
2. A box answers its exact stamped extent: a box at `(2, 1)` of size 4×3 answers `min {2, 1}`,
   `max {5, 3}`.
3. A horizontal line at `(x, y)` of length `n` answers `min {x, y}`, `max {x + n - 1, y}`; a
   vertical line answers `min {x, y}`, `max {x, y + n - 1}`.
4. Shapes at negative coordinates answer a negative `min`: a box at `(-4, -3)` of size 4×3 answers
   `min {-4, -3}`, `max {-1, -1}`.
5. A connector routed around an obstacle answers a footprint that includes the detour cells lying
   outside every declared shape's extent (including the rectangle its endpoints span). The
   implementation measures its fixture before pinning the expected extent; the assertion is written
   from that observation, not predicted.
6. The answer is the diagram's, whole: every stamp counts (a figure wholly behind another still
   counts, as `FootprintSink` counts it), the answer does not depend on any window — neither surface
   takes one — and repeated calls on an unchanged session answer equally.
7. A session footprint answers the diagram that stands now: after `add`, `perform`, `undo` or `redo`
   changes it, the next call measures the changed diagram. Nothing is cached across calls.
8. Both surfaces agree: for any valid description `d`, `footprintDescription(d)` equals
   `MonospaceSession.open(d).footprint()`.
9. Coordinates are never clamped or truncated to a window size: `min` and `max` carry the model's
   signed cell coordinates as they were stamped, including a span no `WindowRect` could hold.
10. A malformed description passed to `footprintDescription` throws an `Error` naming the field,
    exactly as `renderDescription` does; the session method takes no argument and has no refusal of
    its own on a session that stands.

## Examples

An empty diagram, on both surfaces:

```ts
const empty = MonospaceSession.open({ next_id: 1, shapes: [] });
empty.footprint(); // null
footprintDescription({ next_id: 1, shapes: [] }); // null
```

A box at negative coordinates answers a negative `min` (the same coordinates the diagram crate's own
footprint cases already pin):

```ts
const session = MonospaceSession.open({
  next_id: 2,
  shapes: [
    { kind: "box", id: 1, at: { x: -4, y: -3 }, size: { width: 4, height: 3 }, stroke: "light" },
  ],
});
session.footprint(); // { min: { x: -4, y: -3 }, max: { x: -1, y: -1 } }
```

The routed-connector example is rule 5's fixture: a box at `(2, 0)` of size 3×1 between two point
endpoints at `(0, 0)` and `(6, 0)` whose leaving directions face away — left and right — so the
route detours around the obstacle. The declared shapes span `x 0..=6` and `y 0..=0`; the observed
footprint is `min { -1, -1 }`, `max { 7, 0 }`, and the detour cell `(-1, 0)` — the route's first
step from the `from` endpoint — lies outside the declared extent.

```ts
footprintDescription({
  next_id: 3,
  shapes: [
    {
      kind: "box",
      id: 1,
      at: { x: 2, y: 0 },
      size: { width: 3, height: 1 },
      stroke: "light",
      fill: "░",
    },
    {
      kind: "connector",
      id: 2,
      from: {
        at: { kind: "point", x: 0, y: 0 },
        leaving: "left",
        terminal: { kind: "arm" },
      },
      to: {
        at: { kind: "point", x: 6, y: 0 },
        leaving: "right",
        terminal: { kind: "arm" },
      },
      stroke: "light",
    },
  ],
}); // { min: { x: -1, y: -1 }, max: { x: 7, y: 0 } }
```

## What proves it

- Rules 2, 3 and 4 by native tests over description fixtures opened as sessions:
  `a_box_a_horizontal_line_and_a_vertical_line_answer_their_exact_extents` and
  `shapes_at_negative_coordinates_answer_a_negative_minimum`.
- Rule 1 by `an_empty_diagram_answers_no_footprint_on_either_surface`, covering the session and the
  stateless surface; the JavaScript `null` half of rule 1 by the example's runtime assertions
  `session.footprint() === null` and `footprintDescription({ next_id: 1, shapes: [] }) === null`
  (executed against the packaged module by the release smoke test, per #464's decision there).
- Rule 5 by `a_connector_routed_around_an_obstacle_answers_a_footprint_that_includes_the_detour`,
  with the detour cell outside every declared shape's extent named in the assertion.
- Rule 8 by `footprint_description_and_a_session_opened_from_it_answer_the_same_footprint` over the
  example drawing and the routed fixture.
- Rule 7 by `a_session_footprint_follows_add_move_undo_and_redo`, which adds a figure, performs a
  move, undoes it and redoes it, measuring after each step; rule 6 by
  `repeated_footprint_calls_answer_equally_and_a_figure_behind_a_filled_box_still_counts`, asserting
  repeated calls on an unchanged session answer equally and that a figure behind a filled box
  extends the measured bounds beyond what the front box alone stamps, with the wholly-behind
  stamp-counting case held by the sink's own cases in `monospace-core`, and window-independence
  inherited from them and exercised here by measuring a diagram no window was ever chosen for.
- Rule 9 by `a_footprint_wider_than_any_window_is_not_clamped`, placing shapes at `(-32768, -32768)`
  and `(32767, 32767)` — a 65536-cell span on both axes that no `WindowRect` holds — and asserting
  both extremes are returned untouched.
- Rule 10 by `a_malformed_description_is_refused_by_footprint_description_naming_the_field`, a
  malformed-description case per refusal kind the DTO already produces for `renderDescription`, run
  through `footprintDescription`, plus a runtime refusal check in the example.
- The gate's `types` step typechecks the example's footprint use against the facade, and the release
  smoke test runs it against the packaged build. No portable crate's suite is touched.

## Open questions

- None blocking. Extracting the measurement into `Diagram::footprint()` is #480, sequenced after
  this change lands; if that extraction later chooses a different private home for the helper, the
  session and stateless answers here do not change.
- A footprint whose span exceeds what `WindowRect` accepts cannot be rendered whole in one `render`
  call. That is the consumer's documented edge (studio's spec 0009 surfaces the refusal through its
  alert lifecycle), not a reason to clamp the answer here: rule 9 holds.
