---
status: draft
date: 2026-12-12
---

# Expose the editing session to TypeScript

## Why now

Issue #450 asks for a reusable library, not a demonstration: an external Vite/React editor needs to
open a JSON description, perform commands against it with undo and redo, render a window of it, and
serialize it back, all from TypeScript. Issue #442 (a browser playground) is the narrower sibling;
this change extends it to the library a playground and an editor alike would embed, and it does not
build the playground.

[`CONTRIBUTING.md`](../CONTRIBUTING.md) stops and renegotiates any plan proposing WebAssembly
bindings, so this spec is that renegotiation. Two facts from the codebase shape it. The five
portable crates already compile for `wasm32-unknown-unknown` under the gate's `wasm` step
([`xtask/src/main.rs`](../xtask/src/main.rs)), but that is a `cargo check`: there is no `cdylib`, no
`wasm-bindgen` dependency in any crate, and nothing a browser can import. And there is no `cdylib`
precedent to copy: `xtask` is `publish = false` but a plain binary package
([`xtask/Cargo.toml`](../xtask/Cargo.toml)), so the crate settings in D7 are new.

## Scope

### In

- A new crate, `monospace-wasm`, holding no domain logic: a stateful `MonospaceSession` over
  `monospace_editing::Session`, JSON description text at both ends, `wasm-bindgen` bindings, and its
  own serde DTOs at the boundary. The five portable crates are not changed.
- A hand-written TypeScript facade (`index.d.ts` and `package.json`) shipped inside the release
  artifact, and a TypeScript example that exercises it.
- A job in `.github/workflows/release.yml` that builds the bundler target, packages
  `monospace-wasm-v<tag>-bundler.tar.gz` with its `.sha256`, and attaches both to the GitHub
  Release.
- The gate's `wasm` step naming `monospace-wasm`, and the scope amendment in
  [`CONTRIBUTING.md`](../CONTRIBUTING.md) named in D7, both landing in the building stage.

### Out

- The editor itself: selection, viewport scrolling and zoom, keyboard and mouse handling, and file
  picking stay in the consuming React app, exactly as they stay outside `monospace-editing` for the
  terminal callers. The playground of #442 is likewise out.
- Publishing to the npm registry, an SSR or Node target, and a `web` target with an async `init`.
- Choosing a glyph style per render: the catalog is `monospace_glyph_sets::all()`, as the CLI uses.
  A style choice is a later change if a caller needs one.
- Persisting history. `serialize()` hands back the diagram, not the steps, so reopening it starts a
  session with nothing to undo.
- Settling the deliberately unresolved items of the editing model — a session knowing its file, and
  command-as-text for Rust callers. The DTO wire form here is this crate's boundary, not a second
  format for the repository's own callers.

## The decision

**D1 — the session is held by one stateful object, replaced from inside.**

**Answer:** `MonospaceSession` holds one `Session` value. Each mutating call hands the command to
that value and keeps the new `Session` it returns, so from TypeScript the object looks stateful
while the editing model is untouched: no `&mut Session` or `&mut Diagram` is ever handed out
(`docs/editing-model.md` §4). **Why not** stateless functions taking and returning the diagram as
JSON on every call: `serialize` returns the diagram that stands now, and the steps behind it — the
whole of undo and redo — live in the `Session` and cannot be rebuilt from that JSON. A stateless
surface would either lose undo across calls or make the caller shuttle an opaque history token the
library does not otherwise have. **Why not** methods that present the session as mutated in place
over a mutable Rust session: that is precisely the shape §4 refuses, and replacing the held value
costs the caller nothing.

**D2 — both ends of the object are the JSON description text.**

**Answer:** `MonospaceSession.open(json)` parses with `monospace_description::parse` into a
`Diagram` and opens it with `Session::new`; `serialize()` hands back
`monospace_description::serialize` of the diagram that stands. There is no import command and no
file reading in the crate: the caller reads its file — a file picker, a fetch, a test fixture — and
hands over the text. An empty diagram is `open` of `{"next_id": 1, "shapes": []}`, so no second
constructor is offered. **Why not** open taking a `Description` object directly: the file on disk is
text, the React caller already has the text in hand, and one parser means one error vocabulary — the
`serde_json` messages `ParseError` already reports verbatim. **Why not** file paths or an import
operation in the crate: `monospace-description` names neither a file nor a window on purpose, and
joining description to editing is the documented work of a caller; this crate is that caller, not a
third layer doing it for others.

**D3 — the wire types are serde DTOs owned by the new crate; the domain crates gain no serde.**

**Answer:** `monospace-wasm` defines private DTOs mirroring the two vocabularies it crosses.
`Command` is a serde union discriminated by `kind`, one arm per variant of
`monospace_editing::Command` — `move`, `resize`, `rotateLine`, `setStroke`, `setText`,
`invertTerminals`, `moveEndpoint`, `resetEndpoint`, `setEndpointTerminal`, `detachEndpoint`,
`setEndpointLeaving`, `hang`, `forward`, `backward`, `toFront`, `toBack`, `add`, `remove` — with the
variant's own field names, ids as numbers, `setText`'s absent text as `null`, and enum spellings as
the description format already writes them. `ShapeInput` mirrors the description's three shape kinds
(`box`, `line`, `connector`) in their wire forms minus the `id`, which the diagram assigns. Each arm
maps to the editing `Command` or diagram `Shape` in Rust, with a native test per arm. **Why not**
derive `Serialize`/`Deserialize` on `monospace_editing::Command` and reuse the description crate's
types: editing has no serde dependency today and its model leaves command-as-text deliberately
unresolved, while the description types are private by design, the same pattern this crate follows.
The serialization vocabulary belongs at the boundary that needs it. **Why not** pass the objects
through as free-form `JsValue` against the domain types: then nothing but the TypeScript types
stands between a malformed object and a wrong command, and the mapping the DTO tests pin would not
exist.

**D4 — the TypeScript types are a hand-written facade in the artifact, not the generated `.d.ts`.**

**Answer:** the tarball carries an `index.d.ts` and `package.json` written by hand, declaring the
plain-object surface of `## Public surface`; the generated JavaScript and wasm sit behind it. **Why
not** the `.d.ts` `wasm-bindgen` generates: it describes the glue it emitted, so a method taking a
DTO arrives as `perform(command: any)` — no safety exactly where the editor needs it — and
struct-shaped parameters would surface as classes to construct rather than literals to write. Its
output also churns with the generator's version and enumerates the init and glue internals, which
would make a dependency bump a public API change nobody decided. **Why not** generate the types from
the Rust DTOs with a tool such as `tsify` or `ts-rs`: the names would still be the Rust structs'
spelling, the package entry, the owners matrix and the window type would still need curating by
hand, and a dependency would be added to save writing one small file. The cost of hand-writing is
drift, and it is paid where it can be caught: the per-arm mapping tests of D3, and the example
below, which is typechecked and run against the packaged artifact and must mention every `Command`
arm — a missing arm is then a compile error, not a silent lie. Agreed by the maintainer in the #450
discussion.

**D5 — `render(window)` returns the text and who decided each cell, from one drawing.**

**Answer:** `render` takes the caller's window (`{x, y, width, height}`), draws the current diagram
into a fresh buffer with `monospace_glyph_sets::all()` exactly as the CLI's `drawn` does
([`crates/monospace-cli/src/main.rs`](../crates/monospace-cli/src/main.rs)), renders that buffer to
text, and reads each cell's owner back from the same buffer, so `owners` is a `height` by `width`
grid of shape ids or `null`, aligned with the text by construction. **Why not** text alone: the
model asks ownership of the buffer after drawing (`docs/diagram-model.md` §8), and text cannot
answer it — without owners the caller cannot turn a click into a shape or paint a selection. **Why
not** keep the last buffer and answer `ownerAt(x, y)` queries: that couples call order to a second
question and invites asking about a drawing the caller no longer holds; the grid costs one payload
sized by a window the caller chose. **Why not** draw to a canvas in Rust: the diagram measures
nothing and sizes nothing, and the window is the caller's (`docs/model.md` §2, §6; the diagram
model's §7); painting the returned text is the SPA's work.

**D6 — distribution is a checksummed GitHub Release tarball of the bundler target; no registry.**

**Answer:** a new job in `.github/workflows/release.yml` builds `monospace-wasm` with the
`wasm-bindgen` bundler target — the ESM form Vite consumes — packages the generated module, the
hand-written facade and its `package.json` (name `monospace-wasm`, version the tag) as
`monospace-wasm-v<tag>-bundler.tar.gz` plus `.sha256`, and the existing `publish` job attaches it to
the Release the way it attaches the binary archives today. A consumer installs it with
`npm i <release-asset-url>`. The version of `wasm-bindgen` and of anything beside it is pinned with
`=` and, before it is pinned, its version and publication date (at least seven days old) are
reported to the maintainer, per `CONTRIBUTING.md`. **Why not** the npm registry: it needs an
account, a token in CI, and a second version lifecycle for a library with one consumer, while the
Release already verifies tag equals version and publishes checksummed assets. **Why not** the `web`
target: it makes the caller await an `init()` before doing anything, a ceremony the bundler target
exists to remove for a Vite SPA. **Why not** commit the built module to the repository: a binary
artifact in git drifts from the source that supposedly produced it, and reviewers cannot read it.

**D7 — a new crate, named by the gate, and the scope rule amended to say so.**

**Answer:** `monospace-wasm` is a `cdylib` with `publish = false`, depending on the five portable
crates and on `wasm-bindgen`, holding the bindings and DTOs and no domain logic. The building stage
names it in the gate's `wasm` step so "portable because the gate names it" covers it, and amends the
_What is in scope_ section of `CONTRIBUTING.md` to list the crate and qualify its stop rule: this
binding is the agreed exception #450 records, and the next binding stops and renegotiates again.
**Why not** put the bindings in `monospace-cli`: the CLI is the terminal consumer the portable list
deliberately leaves out, and its `main` is a binary, not a library a browser imports. **Why not** in
`monospace-editing`: no serde and no JavaScript belong in the layer that holds a diagram while it is
being changed, and D3 keeps them out. **Why not** in `monospace-description`: that crate knows
nothing of the editing layer, and the junction is the caller's to build (D2).

## Model slice

Implements, without amending: `docs/editing-model.md` §2 (a command means something the diagram does
not name), §3–§5 (a command operates on the session; steps; what a no-op is), §6 (giving a change
back — `undo`/`redo` and `affected_by_undo`/`affected_by_redo` are asked before the move, as the
model prescribes), and §7 (the session hands its diagram out for drawing); `docs/diagram-model.md`
§2 (the diagram holds no buffer, window or picture), §7 (drawing: the caller supplies the window and
the catalog), §8 (ownership is asked of the buffer a drawing just filled, front-most first), and §9
(the seven operations the commands become); `docs/model.md` §2 (the window is origin plus size, and
undo belongs to the layers above the buffer) and §6 (rendering takes a cell reader, a catalog and a
window).

The one rule the models do not yet state is that a caller may hold the `Session` a call returns and
replace what it holds, call after call. The building stage adds that sentence where it belongs — §4
of `docs/editing-model.md`, beside the rule that no `&mut` is handed out — and names this crate as
the first long-lived holder from outside the repository's own binaries. Nothing else in the models
moves: the deliberately unresolved items stay unresolved (see _Out_), and the `CONTRIBUTING.md`
scope amendment of D7 is a document change, not a model change.

## Public surface

The crate appears in the repository as `monospace-wasm` (`cdylib`, `publish = false`) and in
TypeScript as the facade below. Signatures only; the mapping behind them is D3's.

```ts
export class MonospaceSession {
  static open(json: string): MonospaceSession;
  perform(command: Command): number | null;
  add(shape: ShapeInput): number;
  undo(): number | null;
  redo(): number | null;
  canUndo(): boolean;
  canRedo(): boolean;
  serialize(): string;
  render(window: WindowRect): RenderedPicture;
  free(): void;
}

export interface WindowRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface RenderedPicture {
  text: string;
  owners: (number | null)[][];
}

export type Command = { kind: "move"; id: number; by: { x: number; y: number } } | /* … D3 … */;
export type ShapeInput = /* the description's box, line and connector forms, without id */;
```

Return values, in words: `perform` answers the id of the figure the recorded step touched, or `null`
when the command changed nothing and recorded no step. `add` answers the id the diagram assigned.
`undo` and `redo` answer the id of the step they gave back or carried out, or `null` at the ends of
the history. Ids are the diagram's nonzero `u16` identities carried as numbers. `free()` releases
the object; any call after it throws.

## Behavior

1. `open` of a description `serialize` produced yields a session whose `serialize` is that same
   text: the round trip is the identity, history excluded.
2. Opening `{"next_id": 1, "shapes": []}` gives `canUndo()` and `canRedo()` both false; `undo()` and
   `redo()` answer `null` and change nothing, without throwing.
3. A `perform` that changes the diagram records one step and answers the affected id — for the `add`
   arm, the id the diagram assigned. A `perform` that changes nothing (a command naming a figure the
   diagram does not hold, or one whose change gives the figure back) answers `null`, records no
   step, and leaves whatever was ahead of the position ahead of it.
4. `add` assigns the id `next_id` names, answers it, and records a step: `undo()` takes the figure
   back out and answers its id, `redo()` restores it and answers its id.
5. `undo()` and `redo()` answer the step's affected id, taken before the move; at the oldest and
   newest positions they answer `null` and the diagram is unchanged.
6. History survives across calls on one object: two `perform`s followed by two `undo`s return
   `serialize()` to the opened text. That is the stateful point of D1, stated as a rule.
7. `render` answers text from the window it was given and an `owners` grid of exactly `height` rows
   of `width` entries. An untouched cell answers `null`; a cell several shapes wrote answers the
   front-most of them, the one that decided it. The window's origin shifts both together.
8. Invalid JSON to `open`, and a malformed command, shape or window — an unknown `kind`, a missing
   field, a number outside the range the model holds (a zero or oversized id, a negative size) —
   throws an `Error` carrying the underlying message, and leaves the session and its history exactly
   as they were. TypeScript prevents most of these; the boundary refuses the rest.
9. `serialize()` after any sequence is a description `open` accepts, and reopening it reproduces the
   diagram with an empty history: `canUndo()` is false on the reopened session.
10. Adding the crate changes no behavior of the five portable crates: their tests pass unchanged,
    and no test in them is added or modified.

## Examples

Opening a box, moving it, and serializing back — the round trip of rule 1 with one step:

```ts
const session = MonospaceSession.open(
  `{ "next_id": 2, "shapes": [
     { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 },
       "size": { "width": 4, "height": 3 }, "stroke": "light" } ] }`,
);
session.perform({ kind: "move", id: 1, by: { x: 1, y: 0 } }); // answers 1
session.undo(); // answers 1; the box is at x 0 again
session.serialize();
// { "next_id": 2, "shapes": [ { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, … } ] }
```

To render, the same drawing the CLI makes: two boxes, the second in front and overlapping the
first's right-hand column. The window is six by three starting at `(-1, -1)`:

<!-- render: 6x3 at -1,-1
{
  "next_id": 3,
  "shapes": [
    { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 3, "height": 2 },
      "stroke": "light" },
    { "kind": "box", "id": 2, "at": { "x": 2, "y": 0 }, "size": { "width": 3, "height": 2 },
      "stroke": "double" } ] }
-->

```text

 ┌─╦═╗
 └─╩═╝
```

<!-- /render -->

`render({ x: -1, y: -1, width: 6, height: 3 })` answers that text and an `owners` grid whose row for
`y = 0` is `[null, 1, 1, 2, 2, 2]` and whose row for `y = 1` is `[null, 1, 1, 2, 2, 2]`: the shared
column at `x = 2` belongs to shape `2`, which decided it because it stands in front. The first
column is margin, and answers `null`.

A command that changes nothing records nothing (rule 3):

```ts
session.perform({ kind: "move", id: 99, by: { x: 1, y: 0 } }); // answers null
session.canUndo(); // unchanged by the call above
```

None of the TypeScript above has been run: there is no binding to run it against yet. It is what the
building stage's tests and example check, not the record of a run.

## What proves it

- Rule 8's refusal and rule 2's silence are the session's own contract, already pinned by the
  editing and description suites, which pass unchanged (rule 10). What is new is proven in the new
  crate: one native mapping test per `Command` arm (`every_command_kind_maps_to_its_command`), and
  behavior tests by rule — `an_open_serialize_round_trip_is_the_identity`,
  `a_command_that_changes_nothing_records_no_step`, `undo_answers_the_step_it_gave_back`,
  `render_answers_who_decided_each_cell_of_the_window`,
  `a_malformed_command_throws_and_changes_nothing`.
- Rule 7's picture is the `render` block above: the gate's `render` step re-renders it, and the
  owners sentence beside it is the test's expected grid.
- The packaged artifact is proven by the example: a TypeScript file that imports the tarball's
  facade, mentions every `Command` arm, is typechecked against it, and is run. It is exercised in
  the release job against the built tarball, so a facade that lied about the module fails before the
  Release is published, not after.
- The gate's `wasm` step, naming the new crate, compiles the `cdylib` for `wasm32-unknown-unknown`;
  the release job's existing tag-equals-version check covers the artifact's version, and its
  verification loop covers the new assets and their checksums.

## Open questions

- How the example runs without a browser against a bundler-target module — a Vite build of the
  example, a Node loader for the wasm import, or both — is the building stage's to settle and
  report. What is not open is that it runs: D4's drift risk is priced on it.
- Whether a caller will need `render` to choose among the catalog's styles, or a per-cell query
  instead of the grid, is left to the first editor that asks. Both are additive to this surface.
- Issue #442 may yet propose its own binding surface for the playground. If it lands first, this
  crate is what it should embed; if this lands first, #442 narrows to the page around it. Either way
  there is one binding, and this spec is its shape.
