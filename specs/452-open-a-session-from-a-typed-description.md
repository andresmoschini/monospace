---
status: agreed
decided: "#453"
date: 2026-12-12
---

# Open a session from a typed Description object

## Why now

The spec that precedes this one (#450, agreed as #451) closes its D2 with the door nailed shut:
`MonospaceSession.open` takes JSON text, and the object-taking alternative is rejected there. Living
with that answer for a day produces the counterexample that reopens it. A drawing specified
declaratively in TypeScript — an object literal of exactly the shape a description file serializes
to, checked by the compiler — has nowhere to go: the caller must `JSON.stringify` it into the string
`open` accepts, and read it back with `JSON.parse(session.serialize())` to inspect what stands. Both
round trips exist only because the string is the sole dialect at the session's ends, and the
stringify step in the middle is the one the consumer never wanted to write.

This spec is the reconsideration, kept separate because the format's own rule is that extending an
agreed spec is a new spec, not an edit to the old one (`specs/README.md`). It changes exactly one of
the answers given there — the object enters through the same `open`, and leaves through a new
`describe()` — and inherits the rest: the stateful object, the DTOs, the hand-written facade, the
distribution. Its building stage sits on top of #450's crate, so it starts only once that crate
exists on `main`.

## Scope

### In

- `MonospaceSession.open` accepting a strictly typed `Description` object in addition to the JSON
  string it takes today, dispatched at the same boundary, with both call shapes declared in the
  hand-written facade.
- The `Description` type family, already exported from that facade since the render slice, carrying
  `open`'s object and `describe()`'s answer: the envelope with `next_id`, and the three shape kinds
  with their `id`s, a connector's endpoints included.
- `MonospaceSession.describe()` returning the current diagram as a fresh `Description` object.
- Native tests for the object path in `monospace-wasm`, and the packaged example opening an object
  literal, typechecked against the facade.

### Out

- Changing any #450 surface: `serialize()` still returns the string, the object is still stateful,
  and `perform`/`add` still take the id-less `ShapeInput`. The string form of `open` keeps working
  with the same errors.
- Exposing the `core`, `diagram` or `editing` APIs as JavaScript classes in their own right — a
  `Diagram` you can build and query, `Session::new` over it, a `Buffer` you stamp yourself. That is
  a larger cut with its own trait and reference problems, recorded under _Open questions_ rather
  than widened into this one.
- Making `monospace-description`'s types public, or changing any of the five portable crates. The
  conversion here goes through the public `Diagram` API, from inside `monospace-wasm`.
- Accepting a class instance or a `Diagram` handle as the object: what `open` takes is plain data a
  literal can spell.

## The decision

**D1 — one `open`, overloaded, rather than a second door.**

**Answer:** `open` keeps its name and gains a second accepted shape, declared as two overloads in
the facade — `open(json: string)` and `open(description: Description)` — and dispatched on the type
of the JavaScript value at the Rust boundary. **Why not** a separate `openDescription` beside it:
opening is the one act that begins a session, and two names for it would make callers choose by
habit rather than by what they hold, while the facade would carry both entry points through every
future change. **Why not** replace the string with the object altogether: #450's D2 reasoning stands
for the file on disk, which arrives as text, and the string callers that exist — the packaged
example among them — would break for no gain. The overload is the additive form of the change, and
additive is what a complement to an agreed spec has to be.

**D2 — the object builds its diagram through the public `Diagram` API, in array order.**

**Answer:** the boundary deserializes the object into the crate's `Description` DTO, then builds the
diagram the way the description crate's own conversion does, through public calls only:
`Diagram::numbered_from(next_id)`, then `add_under(id, shape)` for each entry in the order written,
then `Session::new` over the result — with no history behind it. **Why not** go object → JSON text →
`parse` inside the crate: the round trip through a string the caller never wrote buys nothing and
spends the error messages on a format nobody spelled, and it would make the object path's behavior
depend on the serializer's canonical choices rather than on the DTO conversion. **Why not** add a
public conversion to `monospace-description` and reuse it: that is a change to a portable crate's
public surface, which #450 promised its building stage would not make, and the conversion itself is
a fold of three public calls whose semantics — numbering resuming at `next_id`, a repeated identity
replacing the figure in its place, order remaining drawing order — this crate inherits by calling
them rather than by restating them.

**D3 — one DTO family, shared with #450's, extended by the envelope and the `id`.**

**Answer:** the `Description` DTO family already lives in `monospace-wasm` from the render slice;
this spec reuses it rather than defining a second spelling of a box. The envelope is `next_id` plus
a list of shapes, each shape is the `ShapeInput` form with the `id` the diagram file carries, and
endpoints, terminals, anchors and offsets are the same DTOs the commands already convert. `next_id`
and every `id` deserialize as nonzero ordinals, the way the file's own reader refuses a zero by
name. **Why not** define the object's shapes separately from `ShapeInput`: there would be two
spellings of a box in one facade — one that `add` takes and one that only `open` takes — drifting
apart at the first change to either. The difference between the two is exactly the `id`, and the
types say so: `ShapeInput` has none because the diagram assigns it, `Description`'s shapes carry one
because a file already did. **Why not** reuse the description crate's private types: they are
private by design, and D3 of #450 already settled that the serialization vocabulary lives at this
boundary.

**D4 — `describe()` is the object's way out; `serialize()` keeps the string.**

**Answer:** a new `describe()` returns the current diagram as a fresh `Description` object —
`next_id` as the diagram's counter stands, shapes in drawing order under their identities — while
`serialize()` continues to answer the canonical JSON text. **Why not** change `serialize` to answer
either shape: its callers expect text they can write to a file, and a return type that is sometimes
one and sometimes the other makes every call site branch on what it already knows. **Why not** leave
inspection to `JSON.parse(session.serialize())` in the consumer: that is the workaround this spec
exists to remove, and it makes the consumer re-derive, untyped, what the crate could hand over typed
from the DTO it already owns in the other direction. The object is a snapshot: it is built per call,
and mutating what it answers changes nothing in the session. The builder writes the canonical
spellings itself, because the core `Glyph` and `Text` values carry no serde of their own: it reads
the public `Diagram` and mirrors the file serializer's choices — absent `fill` or `text` omitted, a
zero `out` omitted, no `leaving` on a reference — with a test per choice.

**D5 — the runtime refuses what the types cannot say.**

**Answer:** malformed objects throw the same way malformed text does, carrying the deserialization
message that names the field: an unknown `kind`, a missing `id`, a zero or oversized `next_id` or
`id`, a number outside the ranges the model holds, a `fill` that is not one grapheme cluster, text
holding a control character. A value that is neither string nor object — a number, `null`, an array
— throws as well, rather than being guessed at. No session is created by a refused call, and one
already open is untouched by refusals in calls made on it. **Why not** validate in a JavaScript
wrapper shipped beside the generated module: the facade is types only, by #450's D4, and a caller
holding raw `JsValue` reach would bypass it; the Rust boundary is the one place every path crosses.
**Why not** promise the messages are the file reader's verbatim: they are the DTO deserializer's,
naming the same fields in the same words where the mistake is the same mistake, which is what a
caller debugging an object literal needs; the string path's messages are unchanged and remain the
file's.

**D6 — a complement to #450, built after its crate, reopening none of its decisions.**

**Answer:** this spec extends the facade #450 defined and is implemented in the same
`monospace-wasm` crate once #450's building stage has landed it on `main`; it does not amend #450's
spec, and where the two disagree the later, narrower answer is the object's entry and the reader's
duty to say why the earlier one was not enough. **Why not** fold the overload into #450 before it
builds: #451 is already the agreement, and editing its D2 in place would make its record read as if
the object door had never been refused — the reconsideration is the history, and it belongs in its
own spec. **Why not** implement it independently of the crate, as a JavaScript-side adapter over
`open(string)`: that is the `JSON.stringify` workaround with a library's name on it, and it would
duplicate the facade's types in a second place with no runtime validation behind them.

**D7 — plain data in, plain data out; no class to construct.**

**Answer:** what `open` accepts is a plain object — a literal of the `Description` type — and what
`describe()` answers is a plain object built for that call. No `Description` class, no constructor,
no prototype to satisfy. **Why not** a class mirroring the Rust struct: the entire point is that the
consumer writes the object they already write in JSON and test fixtures, and a class would make them
construct what they can spell. **Why not** answer a live view bound to the session: the DTO
conversion is per call and cheap at diagram sizes, a view would hold a borrowed diagram across the
boundary — the aliasing the wrapper design exists to avoid — and a snapshot the caller owns is what
a React state update wants anyway.

## Model slice

Implements, without amending: `docs/diagram-model.md` §2 (a diagram is shapes in an order under
identities, numbering resuming where `next_id` says) and §9 (adding under an identity and replacing
what it holds are the diagram's own operations, used here through their public names);
`docs/editing-model.md` §4 and §7 (a session opens over a diagram value and holds no history behind
a fresh one). The file format itself remains `monospace-description`'s (`docs/diagram-model.md`
§1–§2 assign it there, and `docs/editing-model.md` keeps the layers independent): this spec mirrors
its spelling in a boundary DTO and changes neither its types nor its parser, so the model slice #450
named is inherited, not extended. The one amendment to record is to a spec, not a model: #450's D2
is narrowed by this one for the object's entry, by the new-spec rule of `specs/README.md`.

## Public surface

Signatures added to the existing facade of `specs/450-expose-the-editing-session-to-typescript.md`;
the `Description` family is already there from the render slice and is repeated here to show the
shapes `open` accepts and `describe()` answers:

```ts
export class MonospaceSession {
  static open(json: string): MonospaceSession;
  static open(description: Description): MonospaceSession;
  describe(): Description;
  // open(string), perform, add, undo, redo, canUndo, canRedo, serialize, render, free: as in #450
}

export interface Description {
  next_id: number;
  shapes: DescriptionShape[];
}

export type DescriptionShape = /* box, line and connector forms, each carrying its id */;
```

The shape, endpoint, terminal, anchor and direction spellings are the description format's own — the
same ones #450's `ShapeInput` already mirrors, with the `id` present because a description, not the
diagram, assigned it. `describe()` answers the canonical spelling of that format: an absent `fill`
or `text` stays absent, a reference endpoint carries no `leaving`, and an `out` of zero is not
written, exactly as `serialize()` writes the file.

## Behavior

1. Opening an object and opening its JSON text yield the same diagram: for any valid `Description`
   value `d`, `open(d).serialize()` equals `open(JSON.stringify(d)).serialize()`.
2. `open(d).describe()` equals the canonical object form of `d` — the same normalization `serialize`
   applies to text — and a second `describe()` on an untouched session answers an equal object.
3. The string form is unchanged: `open(string)` parses, refuses and reports exactly as #450
   specified, and `serialize()` still answers text.
4. An opened object starts with an empty history: `canUndo()` and `canRedo()` are false however many
   shapes it carried, and figures added afterwards step through the resumed numbering — the
   `next_id` it arrived with, stepping over any ordinal a figure already sits under.
5. Entries are held in array order, which is drawing order: the last entry decides a shared cell. A
   repeated `id` replaces the earlier figure in its place, as it does when the same entries arrive
   as text, and a connector may name a figure written after it.
6. A malformed object refuses by throwing, naming the field: a missing `next_id`, `shapes` or `id`,
   an unknown `kind` at any level, a zero `next_id` or `id`, a number outside its range, a `fill` of
   more than one grapheme cluster, text with a control character other than a newline. A value that
   is neither string nor plain object — a number, `null`, an array — throws too.
7. `describe()` is a snapshot: mutating the object it answered — moving a figure, pushing a shape —
   changes nothing in the session, and the next `describe()` answers as if the mutation had not
   happened.
8. No behavior of the five portable crates changes: the object path is conversion glue in
   `monospace-wasm` over their public APIs, and their tests pass unchanged.

## Examples

A drawing defined declaratively — two overlapping boxes, a connector hung from one to the other, and
a captioned box — opened straight from the literal:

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

const session = MonospaceSession.open(drawing); // no stringify, no recorded steps
session.canUndo(); // false
session.describe().shapes.length; // 4
```

The same literal as text keeps working, for a file read from disk:

```ts
const fromFile = MonospaceSession.open(await file.text());
fromFile.serialize() === session.serialize(); // true, for the same drawing
```

What the compiler refuses is already visible above: a `leaving` on a reference endpoint, a missing
`id`, or a `kind` nobody defined does not typecheck. What it cannot refuse, the boundary does:

```ts
MonospaceSession.open({ next_id: 0, shapes: [] }); // compiles; throws, naming `next_id`
```

None of the session TypeScript above has been run: the `Description` types and the render call
already exist and are exercised by the release smoke test, but the overload and `describe()` do not
exist yet. They are what the building stage's tests and example check, not the record of a run.

## What proves it

- Rule 1 is one native test over fixtures:
  `an_object_description_opens_the_same_diagram_as_its_json_text`, comparing `serialize()` of both
  paths, connector fixture included so references between entries are exercised in both spellings.
- Rule 2 and rule 7 by `describe_answers_the_canonical_object_of_the_diagram` and
  `mutating_a_described_object_does_not_change_the_session`.
- Rule 6 by `a_zero_next_id_in_an_object_description_is_refused_by_name` and a malformed-object case
  per refusal kind the DTO can produce; rule 4 by `an_opened_object_starts_with_no_history`, which
  also adds a figure and checks the resumed numbering steps over a held ordinal.
- The packaged example already carries a `Description` literal for `renderDescription`; it gains the
  session call above beside that literal, typechecked against the facade in the release job as #450
  requires — the overload's object arm is then compile-checked, not merely declared.
- The gate's `specs` and the full `cargo xtask check` cover this document; no portable crate's suite
  is touched (rule 8).

## Open questions

- Exposing `core`, `diagram` and `editing` as faithful JavaScript modules — a `Diagram` class one
  can build, query and draw, `editing.Session.new(diagram)`, a concrete `Buffer` standing in for the
  sink and reader traits — is the larger cut this spec deliberately does not take. If it lands
  later, `open` gains no third shape by force: a `Diagram` handle would arrive by its own named
  door, or not at all, and that spec decides.
- Whether `describe()` should also be the answer to a future `serialize` variant for other formats
  is not asked today: export formats beyond plain text remain stopped-and-renegotiated by
  `CONTRIBUTING.md`, and this object is the description format, not a new one.
- This spec is agreed before #450's building stage lands, so its building branch waits for the
  crate. The DTOs this spec reuses are #450 D3's; agreeing them twice, here and there, is the cost
  of keeping the two changes separable.
