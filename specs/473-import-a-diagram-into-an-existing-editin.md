---
status: draft
date: 2026-12-16
---

# Import a diagram into an existing editing session as one step

## Why now

The web app built on this session (andresmoschini/monospace-studio#15) generates drawings and writes
them into the live canvas, on top of whatever the session already holds. Today that caller can only
open a fresh session — discarding the current diagram and its history — or add figures one at a time
under identities it must invent not to collide. There is no way to merge a whole parsed diagram into
the session as one gesture that can be undone. This lands together with #478: the generation flow
clears the canvas (#478) and imports into it (this issue), and the affected spelling both steps
record is settled in #478's D3 and D4, which this spec inherits rather than deciding again. Import
therefore builds after #478's `Affected::Whole` has landed.

## Scope

### In

- `Command::Import { diagram }` in `monospace-editing`, carried out through `Session::perform`: the
  retained figures of the handed diagram are appended in their drawing order under fresh identities,
  references among them are renamed to the new identities, and the merge records exactly one step.
- A figure-renaming operation on `Shape` in `monospace-diagram`, taking the old-to-new mapping (D3).
- The WASM `MonospaceSession` command union gaining `{ kind: "import"; diagram: Description }`,
  answering with the scope spelling #478 settled (D5).
- A preparatory structural step, in its own commit before the behavior lands: `Command`, `Action`
  and `Reply` cease to derive `Debug`, `PartialEq` and `Eq`, keeping `Clone`, and the comparisons
  that relied on those derives become pattern matches (D2).

### Out

- Replacing the session's diagram. Opening a fresh session (`Session::new`, `open`) remains the way
  to replace; import only ever adds.
- A new `Session` method beside `perform` that hands back the assigned identities. They are derived
  from the diagrams before and after, per D4.
- Reading files inside any crate, and a File-menu entry in the TUI. Both are later callers.
- Carrying over the source diagram's identities or its `next_id`, and rescuing the `u16` identity
  ceiling: the destination's own numbering and its existing refusal stand (rule 9).
- Repairing broken references. A connector whose endpoint names a figure outside the imported set is
  not imported at all (D3); nothing is detached, frozen or guessed at.
- The deferred multi-figure walk and a several-figures scope, both inherited as open questions from
  #478.

## The decision

**D1 — `Import` is a command carrying a parsed `Diagram`, recorded as one step.**

**Answer:** `Command::Import { diagram: Diagram }`, carried out through `Session::perform` like
every other command. The caller parses (`monospace_description::parse` or builds a diagram
otherwise) and hands the diagram over; `monospace-editing` gains no dependency on
`monospace-description` and learns nothing of JSON. A successful import records one step with
`Affected::Whole` — every figure of the diagram the command operated on, per #478's D3 — however
many figures it retained, so one undo removes the whole import and one redo restores it under the
same identities. **Why not** a `Session::import` method beside `add`: the session is where a gesture
is recorded whole, and a second door would have to re-derive the recording, the branch discard and
the no-op rule that `perform` already owns. **Why not** one `Add` per figure from the caller: that
records one step per figure, which is the #285 mistake this command exists to avoid. **Answered by**
the maintainer, in the conversation that opened this branch (2026-12-16).

**D2 — `Command` gives up `Debug`, `PartialEq` and `Eq` before `Import` lands.**

**Answer:** a preparatory, purely structural commit drops those derives from `Command` (public),
`Action` and `Reply` (the TUI's vocabulary, which derive through `Command`), leaving `Clone`; the
comparisons that used them — two production checks against `Reply::Ignored` and the test assertions
on replies and actions — become pattern matches. No behavior changes, and the gate proves it before
anything else lands. **Why not** compare an imported diagram by value, with hand-written
implementations in the editing crate: the comparisons being preserved serve no production decision
today, and a hand-written equality that walks the imported figures would exist only to keep derives
alive for a crate-internal `Action`. **Why not** compare by identity, or always unequal: a value
copied to another address is not the same object to pointer comparison, so even a clone would
compare unequal; and always-unequal breaks the reflexivity `Eq` promises — an instruction would not
equal its own clone. **Why not** teach `Diagram` those derives: the editing model states that a
diagram holds no equality of its own, and derived equality would count the source `next_id`, which
an import ignores, making two identical imports unequal. Following the change-easy-first rule: with
equality and debug printing gone, adding a variant that holds a `Diagram` —a type that derives only
`Clone`— breaks nothing, and the behavioral commit that follows is the small one. **Answered by**
the maintainer, in the conversation that opened this branch (2026-12-16).

**D3 — renaming lives in the diagram crate; connectors hung from omitted figures are omitted.**

**Answer:** `monospace-diagram` gains the figure mutation, and the editing layer orchestrates.
Import runs in two passes with the destination's own operations: first, each retained figure of the
source is `add`ed in drawing order, which assigns its fresh identity and lands it in front of the
existing figures in their relative order; then each is `replace`d by its renamed copy, with
references among the retained figures rewritten through the mapping the first pass built. A retained
connector is one whose endpoints are absolute points or references to retained figures. A connector
with an endpoint naming a figure outside that set is not imported, and the omission repeats until no
retained connector names an omitted figure. **Why not** rebuild connectors by hand in the editing
layer: the shapes' fields are public, so it could, but then two crates know a connector's anatomy,
and the editing model is explicit that a command becomes a figure mutation of the diagram
(`Shape::with_stroke` and its siblings), never a rebuild written by the caller layer. **Why not**
precompute the new identities arithmetically and add each figure already renamed: that duplicates
`add`'s counter logic —stepping over taken ordinals, stopping at the ceiling— in a second crate,
where the two could drift. **Why not** leave outside references pointing at the destination's
numbers, freeze them, or refuse the whole import: a frozen point does not exist for a figure absent
from the source; refusing loses a whole sound import over one broken connector; and an untouched
number either silently hangs from an unrelated destination figure that happens to hold it, or lies
not drawn in the diagram waiting for that number to be issued. Omitting the connector is the one
answer that neither invents an attachment nor strands an invisible figure. **Answered by** the
maintainer, in the conversation that opened this branch (2026-12-16).

**D4 — the assigned identities are handed back by derivation, and nothing else is returned.**

**Answer:** neither `Session::perform` nor the WASM `perform` answers the old-to-new mapping or the
assigned identities. The contract is derivable from what the caller already holds: the retained
figures of the source, in drawing order, pair one-to-one with the figures the import appended — in a
Rust session, read off the diagrams held before and after (a session is a value, so the before state
is still in hand); in WASM, off `describe()` before and after. An identity the destination handed
out is never one the before diagram held, so the appended tail is exact, and the pairing needs no
new surface in either crate. **Why not** return the mapping from a dedicated method or a special
WASM answer: it would be a second door besides `perform` for one command, and in WASM it would make
`perform` answer a list for import while undo and redo of the same step answer `"whole"` — two
spellings for one step, where the caller can derive the list from answers it already has. **Why
not** return only the assigned identities, unpaired: the caller still has to pair them by order to
know which is which, which is the derivation above with the source list thrown away. **Answered by**
the maintainer, in the conversation that opened this branch (2026-12-16).

**D5 — the WASM surface takes a description object and answers the inherited scope.**

**Answer:** the command arm is `{ kind: "import"; diagram: Description }` in
`crates/monospace-wasm/index.d.ts`, deserialized through the same object description the facade
already carries for `open`, and converted to a `Diagram` the same way. `MonospaceSession` needs no
new method: this extends the command union of #450's D2/D3 the way #478's `clear` does. The answers
are #478's D4 unchanged — `number` for one-figure steps, `"whole"` for a successful import and for
undoing or redoing it, `null` when an import changed nothing (empty source, or every figure omitted
under D3). A malformed description throws naming the field, as `open` refuses a malformed object,
and leaves the session and its history untouched. **Why not** also accept description text inside
the command, as `open` does: every other `perform` payload is a typed object, and a text arm would
carry a second parsing path and a second error vocabulary for one command; a caller holding JSON
text converts it once, in its own layer. **Answered by** the maintainer, in the conversation that
opened this branch (2026-12-16).

## Model slice

- [`docs/editing-model.md`](../docs/editing-model.md): §2 gains the `Import` row — it becomes `add`
  per retained figure, then `replace` by the renamed copy — and the section's rule that each command
  says which operation it becomes becomes _one or more of the diagram's eight operations, carried
  out as a single session step_; §5 records that an import's scope is `Affected::Whole` over its
  source diagram (#478's D3); §9's property is reworded to match, and its list of reached operations
  gains `clear` (#478) with import reaching `add` and `replace` in sequence. §5 also gains the
  omission rule's home: a step is only recorded for the diagram the command left, and a command
  whose retained set is empty leaves the diagram it found.
- [`docs/diagram-model.md`](../docs/diagram-model.md) §9 _Changing a diagram_: the figure mutations
  go from twelve to thirteen with the renaming mutation, which rewrites the references of a
  connector's endpoints named in the mapping and leaves every other figure and every unlisted
  reference as it was. No diagram operation is added: import is `add` and `replace` composed by the
  editing layer, recorded as one step by the session.

## Public surface

Signatures only.

```rust
// monospace-diagram
impl Shape {
    pub fn with_renamed_references(&self, renames: &[(ShapeId, ShapeId)]) -> Self;
}

// monospace-editing
pub enum Command {           // Clone only, per D2
    Import { diagram: Diagram },
};
```

```ts
export type Command =
  | /* … unchanged arms … */
  | { kind: "import"; diagram: Description };

export class MonospaceSession {
  perform(command: Command): number | "whole" | null; // inherited from #478 D4
  undo(): number | "whole" | null;
  redo(): number | "whole" | null;
  // add(shape): number, and open/canUndo/canRedo/serialize/describe/render/footprint: unchanged
}
```

## Behavior

1. The retained figures land in front of the existing ones, in their source drawing order, under
   fresh identities from the destination's counter (stepping over taken ordinals as `add` always
   does). The destination's pre-existing figures keep their identities, places and contents; the
   source identities and the source `next_id` do not carry over.
2. A retained connector's endpoints that referenced retained figures now reference the new
   identities, with anchor, offset, standoff and terminal preserved. Absolute endpoints are
   unchanged. A retained figure's other fields are unchanged.
3. A connector with an endpoint referencing a figure outside the retained set is not imported; the
   omission propagates to connectors referencing omitted figures until the retained set is closed
   under its references. Boxes and lines are always retained.
4. One successful import is one step: undo removes exactly the retained figures and restores the
   diagram as it was, pre-existing figures included; redo brings the retained figures back under the
   same new identities and rehangs their connectors as rule 2 left them.
5. An import whose retained set is empty — an empty source, or every figure omitted under rule 3 —
   changes nothing: no step is recorded, what was ahead stays ahead (#285), and the WASM answer is
   `null`.
6. A changing import carried out from behind the end of the history discards what was ahead, as
   every changing command does.
7. `affected_by_undo` and `affected_by_redo` answer `Whole` for an import step, in both directions;
   a TUI walk crossing it clears the selection provisionally, per #478's D5.
8. The assigned identities are derivable per D4: the retained source figures, in drawing order, pair
   one-to-one with the figures appended to the destination, in the same order.
9. The destination counter advances past every ordinal the import was issued. If no ordinal is left
   part-way through, the existing `add` refusal stands: the perform does not return, and the
   caller's session value is untouched because no step was ever recorded from it.
10. A malformed WASM description throws, naming the field, and leaves the session and its history
    exactly as they were. A successful import answers `"whole"`; undoing or redoing it answers
    `"whole"`; an import under rule 5 answers `null`.

## Examples

_None of this has been observed: it is what the acceptance list checks, not the record of a run._

The destination holds Client (1) and Server (2), its counter standing at 3. The source is handed
over as a description whose counter is irrelevant — say 9:

```json
{
  "next_id": 9,
  "shapes": [
    {
      "kind": "box",
      "id": 1,
      "at": { "x": 0, "y": 0 },
      "size": { "width": 9, "height": 3 },
      "stroke": "light",
      "text": "Database"
    },
    {
      "kind": "connector",
      "id": 2,
      "from": {
        "at": { "kind": "reference", "shape": 7, "anchor": "right" },
        "terminal": { "kind": "arm" }
      },
      "to": {
        "at": { "kind": "point", "x": 20, "y": 1 },
        "leaving": "right",
        "terminal": { "kind": "arm" }
      },
      "stroke": "light"
    },
    {
      "kind": "box",
      "id": 3,
      "at": { "x": 12, "y": 0 },
      "size": { "width": 7, "height": 3 },
      "stroke": "light",
      "text": "Cache"
    },
    {
      "kind": "connector",
      "id": 4,
      "from": {
        "at": { "kind": "reference", "shape": 1, "anchor": "right" },
        "terminal": { "kind": "arm" }
      },
      "to": {
        "at": { "kind": "reference", "shape": 3, "anchor": "left" },
        "terminal": { "kind": "arm" }
      },
      "stroke": "light"
    }
  ]
}
```

The connector numbered 2 hangs from a figure 7 that the source does not hold, so it is omitted (rule
3). The retained figures —1, 3, 4— are appended under the destination's fresh identities 3, 4, 5,
and connector 4 now hangs from 3 to 4. The destination afterwards, in drawing order: Client (1),
Server (2), Database (3), Cache (4), connector (5) hanging from 3 to 4; its counter stands at 6.
`perform` answered `"whole"`. Pairing the retained source figures (Database, Cache, connector) with
the appended tail (3, 4, 5) recovers the mapping (D4).

One undo removes figures 3, 4 and 5 and leaves Client and Server exactly as they were; one redo
brings all three back under 3, 4 and 5. Importing `{"next_id": 2, "shapes": []}`, or a source
holding only the omitted connector, changes nothing and answers `null`.

## What proves it

None yet. The tests do not exist; the building stage names the test that holds each rule in
`## Behavior`, and a rule with no test named against it is unfinished.

## Open questions

- The deferred multi-figure walk and a several-figures scope, inherited from #478: when a TUI entry
  point first produces a `Whole` step, whether crossing it should restore a selection; and when a
  command first names several figures at once, extending the recorded scope with their identities.
  Neither exists today, so no iteration beyond `One`/`Whole` is recorded.
- Sequencing against #478: this spec's `Whole` spelling and the eighth diagram operation are #478's
  to land first. If #473 were built first, it would have to settle `affected` itself — which is the
  duplication both specs exist to avoid.
