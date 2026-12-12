---
status: agreed
decided: "#456"
date: 2026-12-12
---

# Render a typed Description object through WASM

## Why now

The first thing the new TypeScript app needs is the smallest thing in this whole line of work: take
a drawing that already exists as a typed object and render it — text in a window, with who decided
each cell. Everything else agreed so far — the stateful session with its commands and history, and
the object door into it — is more than that first objective needs, and building all of it before the
app can draw its first picture puts the largest part first.

This spec carves that first objective out as a precursor slice: one stateless function, in the same
`monospace-wasm` crate the later specs reserve, under the same package and type names, so that when
the full facade's building stage extends the crate the slice is its foundation rather than a rival
to it. The distribution of the slice is the next spec after this one (#455); this one ends at a
crate, a facade and an example that render.

## Scope

### In

- The `monospace-wasm` crate skeleton: `cdylib`, `publish = false`, depending on the portable crates
  and on `wasm-bindgen` (pinned per `CONTRIBUTING.md`: exact version, reported with its publication
  date before pinning).
- One exported function, `renderDescription(description, window) -> { text, owners }`, taking the
  strictly typed `Description` object — envelope, shapes with their ids, connector endpoints — and
  the caller's window.
- The hand-written TypeScript facade for that surface: the `Description` type family, `WindowRect`,
  `RenderedPicture`, and the `package.json` the later distribution packaging will ship unchanged.
- Native tests for the conversion and the drawing, a TypeScript example rendering one of the
  repository's own drawings, and the gate's `wasm` step naming the new crate.

### Out

- Any session: no state, no commands, no history, no `serialize`/`describe` back out. What renders
  here, `MonospaceSession` renders later through the same drawing routine.
- Distribution: no release job, no tarball attached anywhere. That is #455's spec, and it builds on
  this crate existing.
- Choosing the glyph catalog or a style per call: the catalog is `monospace_glyph_sets::all()`, as
  #450 decided for its render.
- Changing any portable crate: the conversion goes through public `Diagram` calls from inside the
  new crate, and their tests pass unchanged.

## The decision

**D1 — a stateless function, because the slice has no state to hold.**

**Answer:** the crate exports one free function, `renderDescription(description, window)`, with no
object to construct and nothing remembered between calls. **Why not** a minimal `MonospaceSession`
carrying only `open` and `render`, as a down payment on #450: a session that cannot be performed
against, serialized or undone is a third shape of the same concept, and the consumer would hold an
instance whose whole reason to exist arrives in the next stage. The function is the honest size of
the need, and #450's session can call the same drawing routine underneath — the precursor is the
routine, not a prototype of the class. **Why not** take the JSON string instead: that is #450's
surface for files, and the slice exists precisely because the app's drawings are born as objects.

**D2 — same crate, same package, same type names as #450 and #452 reserve.**

**Answer:** the crate is `monospace-wasm`, the package is `monospace-wasm`, and the facade exports
`Description`, its shape/endpoint/terminal family, `WindowRect` and `RenderedPicture` under the
spellings #452's spec already lays out — because this slice is where those types are first defined
in code, and the later specs inherit them rather than redefining them. **Why not** a separate
render-only crate or package: it would be merged or duplicated by #450's building stage anyway, and
every consumer import written against it would break in that merge. A precursor that keeps the final
names costs nothing now and is the only version of the slice that does not have to be undone.

**D3 — the object becomes a diagram through public calls, then draws once.**

**Answer:** the boundary deserializes the `Description` DTOs, builds the diagram with
`Diagram::numbered_from(next_id)` and `add_under(id, shape)` in array order, draws it into a fresh
buffer over the caller's window with `monospace_glyph_sets::all()`, and answers the buffer's text
with each cell's owner read back from that same buffer. **Why not** stringify the object and hand it
to `monospace_description::parse`: the string is an implementation detail the caller never wrote,
the errors would name a format instead of the object as spelled, and the DTO conversion this path
needs is the one #452 will reuse for `open` regardless — doing it here first is doing it once. **Why
not** add a public object conversion to `monospace-description`: a portable crate's surface change,
which #450 promised its building stage would not make and which this slice must not need either;
three public `Diagram` calls are the whole conversion.

**D4 — `owners` rides along from the first version.**

**Answer:** the result is `{ text, owners }` — a `height` by `width` grid of shape ids or `null`,
aligned with the text — exactly the shape #450's `render` already promises. **Why not** text alone
for the slice and owners later: owners cost one read per cell from a buffer that already exists, the
result type would change under the first consumer, and a renderer that cannot say who decided a cell
cannot answer the first question an interactive app asks of a picture. The slice is smaller for
having no session; it is not smaller for having a poorer picture.

**D5 — refusals name the field, at the Rust boundary.**

**Answer:** a malformed object throws carrying the deserialization message: a missing `next_id`,
`shapes` or `id`, an unknown `kind` at any level, a zero `next_id` or `id`, a number outside the
range the model holds, a `fill` that is not one grapheme cluster, text with a control character
other than a newline. The TypeScript types refuse the structural half at compile time; the boundary
refuses the values. **Why not** validate in JavaScript beside the facade: the facade is types only
(#450's D4), and there is no shipped JS of our own to put validation in — the generated module is
the only runtime, so the Rust boundary is where every caller crosses. There is no session to leave
untouched here; a refusal answers nothing, and the next call starts clean by construction.

**D6 — precursor, sequenced first, extending nothing and replaced by nothing.**

**Answer:** this slice merges and is built before #450's building stage, and #450's stage extends
this crate rather than recreating it: its `MonospaceSession` calls the drawing routine defined here,
its DTOs are these DTOs, and its distribution job (#455) already packages the crate when the full
facade arrives. **Why not** fold the slice into #450's building stage as its first commit: the stage
is one pull request, and the app cannot consume a commit — it consumes merges and releases — so
folding would deliver the render function at exactly the moment all of #450 does, which is the wait
this slice exists to remove. **Why not** fold it into #452: that spec extends an `open` that needs
the session this slice deliberately does not build.

**D7 — the gate names the crate here, not later.**

**Answer:** the building stage adds `monospace-wasm` to the `wasm` step's list in
`xtask/src/main.rs`, so the crate is portable-checked from its first commit, and `CONTRIBUTING.md`'s
scope section gains the crate as part of the same change #450's D7 already describes for its stage —
written once, here, and not rewritten there. **Why not** leave the naming to #450's building stage:
a crate that exists on `main` without the step naming it is outside the guarantee by the rule
`CONTRIBUTING.md` states, and the gap would be invisible precisely when the app starts depending on
the build.

## Model slice

Implements, without amending: `docs/diagram-model.md` §2 (a diagram is shapes in an order under
identities, numbering resuming at `next_id`), §7 (drawing: the caller supplies the window and the
catalog) and §8 (ownership is asked of the buffer a drawing just filled, front-most first);
`docs/model.md` §2 and §6 (the window is origin plus size; rendering takes a cell reader, a catalog
and a window — here the concrete buffer stands in for the reader). No editing-model section is
touched, because no session exists in this slice. The description format stays
`monospace-description`'s; the DTOs here mirror its spelling at the boundary, as #450 and #452
settled. Nothing in the models changes.

## Public surface

The whole of it, in the facade's spelling:

```ts
export function renderDescription(
  description: Description,
  window: WindowRect,
): RenderedPicture;

export interface Description {
  next_id: number;
  shapes: DescriptionShape[];
}

export type DescriptionShape = /* box, line and connector forms, each carrying its id */;
export interface WindowRect { x: number; y: number; width: number; height: number }
export interface RenderedPicture { text: string; owners: (number | null)[][] }
```

`DescriptionShape`, endpoint, terminal, anchor and direction spellings are the description format's
own, shared with #452's definitions. `owners[r][c]` answers the id of the front-most figure that
decided that cell of the window, or `null` where none did.

## Behavior

1. Rendering a description answers the text of its shapes drawn into the given window, and an
   `owners` grid of exactly `height` rows of `width` entries aligned with that text.
2. A cell several shapes wrote answers the front-most of them; array order is drawing order, so the
   last entry decides a shared cell, and an untouched cell answers `null`.
3. The same description and window answer the same picture on every call: the function holds no
   state, and no call's refusal or result affects the next.
4. Entries are held under the ids they carry, in the order written: a repeated `id` replaces the
   earlier figure in its place, and a connector may name a figure written after it, both as they
   behave when the same entries arrive as file text.
5. A malformed description or window throws, naming the field: a missing `next_id`, `shapes` or
   `id`; an unknown `kind`; a zero `next_id` or `id`; a number outside its range; a `fill` of more
   than one grapheme cluster; text with a control character other than a newline; a window with a
   negative or non-integer size. Structural mistakes the types express — a missing `id`, a `leaving`
   on a reference endpoint — do not compile in the first place.
6. No portable crate changes behavior: their tests pass unchanged, and the gate's `wasm` step
   compiles the new crate for `wasm32-unknown-unknown` beside them.

## Examples

The drawing from #452's example, rendered from the object — no string, no session:

```ts
const drawing: Description = {
  next_id: 28,
  shapes: [
    {
      kind: "box",
      id: 1,
      at: { x: 0, y: 0 },
      size: { width: 4, height: 3 },
      stroke: "light",
      fill: "░",
    },
    {
      kind: "box",
      id: 3,
      at: { x: 46, y: 17 },
      size: { width: 15, height: 12 },
      stroke: "light",
      fill: "░",
    },
    {
      kind: "connector",
      id: 10,
      from: {
        at: { kind: "reference", shape: 3, anchor: "right", offset: { dx: 0, dy: 0 } },
        terminal: { kind: "arm" },
      },
      to: {
        at: { kind: "reference", shape: 1, anchor: "bottom", offset: { dx: 1, dy: 0 }, out: 1 },
        terminal: { kind: "symbol", style: "solid" },
      },
      stroke: "light",
    },
    {
      kind: "box",
      id: 27,
      at: { x: 0, y: 15 },
      size: { width: 27, height: 6 },
      stroke: "light",
      text: "Hello\nWorld!",
    },
  ],
};

const picture = renderDescription(drawing, { x: -1, y: -1, width: 62, height: 31 });
picture.owners[2][2]; // 1 — a filled interior cell of the first box
```

What the types refuse is visible in the literal: a missing `id`, a `leaving` on the reference
endpoints above, or a `kind` nobody defined does not compile. What they cannot refuse, the boundary
does:

```ts
renderDescription({ next_id: 0, shapes: [] }, window); // compiles; throws, naming `next_id`
```

None of the TypeScript above has been run: the crate does not exist yet. It is what the building
stage's tests and example check, not the record of a run.

## What proves it

- Rules 1–4 by native tests in the new crate:
  `rendering_an_object_answers_the_text_and_owners_of_its_window`,
  `the_front_most_shape_decides_a_shared_cell`, `a_repeated_identity_replaces_in_its_place`.
- Rule 5 by `a_zero_next_id_is_refused_by_name` and one malformed-description case per refusal the
  DTOs can produce.
- The example picture is proven two ways: the native tests hold the same drawing's text, and the
  TypeScript example — the literal above, trimmed to what it draws — is typechecked against the
  facade and built in the building stage. Running it without a browser belongs to the mechanism
  #455's smoke test settles; until then that half is named unfinished rather than claimed.
- Rule 6 by the gate: the `wasm` step naming the crate, and the full `cargo xtask check`.

## Open questions

- How the example is _run_ without a browser against a bundler-target module — a Vite build, a Node
  loader for the wasm import, or both — is the building stage's to settle and report. The
  distribution spec (#455) owes the same answer under pressure, because its smoke test cannot
  publish past a facade it has not executed.
- Whether the function should also accept the JSON string, as a convenience for file-born drawings,
  is left to whoever first wants both doors in this slice. #450's session keeps the string door, so
  the question here is only whether the precursor grows one before it is absorbed.
- If #450's building stage is delayed long past this slice, the slice's crate will accrete the
  facade's needs ad hoc. The guard is D6: additions land as the later spec's building work, not as
  patches here.
