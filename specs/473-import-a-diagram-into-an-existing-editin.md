---
status: implemented
decided: "#486"
implemented: "#488"
date: 2026-12-16
---

# Import a diagram into an existing editing session as one step

## Why now

The web app (andresmoschini/monospace-studio#15) needs to merge a generated drawing into the live
canvas in one step it can undo. Opening a fresh session loses the current drawing and its history;
adding figures one at a time records a step per figure.

Import builds after clear (issue #478) and inherits `Affected::Whole` and its WASM spelling from
that spec's D3 and D4. When generation clears a nonempty diagram and then imports a nonempty result,
the first undo leaves the canvas empty and the second restores the old drawing.

## Scope

### In

- `Command::Import { diagram }` in `monospace-editing`, carried out through `Session::perform`: the
  retained figures of the handed diagram are appended in their drawing order under fresh identities,
  references among them are renamed to the new identities, and the merge records exactly one step.
- A figure-renaming operation on `Shape` in `monospace-diagram`, taking the old-to-new mapping (D3).
- The WASM `MonospaceSession` command union gaining `{ kind: "import"; diagram: Description }`,
  answering with the scope spelling #478 settled (D5).
- A preparatory commit adapting the traits and their consumers (D2). Its only purpose is to let a
  command hold a `Diagram`, so it belongs to this change.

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
`Affected::Whole` for the import as a unit, even when it retained only one figure. One undo removes
the whole import and one redo restores it under the same identities. **Why not** a `Session::import`
method beside `add`: the session is where a gesture is recorded whole, and a second door would have
to re-derive the recording, the branch discard and the no-op rule that `perform` already owns. **Why
not** one `Add` per figure from the caller: undo would remove only the last figure rather than the
whole import. **Answered by** the maintainer, in the conversation that opened this branch
(2026-12-16).

**D2 — `Command` gives up `Debug`, `PartialEq` and `Eq` before `Import` lands.**

**Answer:** drop those derives from `Command` and the TUI's `Action` and `Reply`, keeping `Clone`.
This breaks callers relying on those public `Command` traits, even though editing behavior stays the
same. The TUI's `ContextMeaning`, `ContextAction` and `ContextBlock` also derive `Debug` through
`Action`. Adapt that chain, match `Reply::Ignored` by variant, and keep the editing diagnostics and
TUI and WASM tests checking the actual variants and payloads without requiring those traits. **Why
not** implement equality on `Command` by hand: the production check asks only whether a reply was
ignored. Walking two diagrams to answer a question no caller here asks, or inventing a debug format
for them, is unnecessary. **Why not** compare addresses or always report unequal: a clone could
compare unequal or a value could fail to equal itself. **Why not** derive equality on `Diagram`:
that would count the source `next_id`, which import ignores, and introduce diagram equality just for
this command. **Answered by** the maintainer, in the conversation that opened this branch
(2026-12-16).

**D3 — renaming lives in the diagram crate; connectors hung from omitted figures are omitted.**

**Answer:** `monospace-diagram` gains the figure mutation, and the editing layer orchestrates. Start
with all source figures and repeatedly drop connectors naming a missing or dropped figure. Then
`add` each survivor in drawing order, keeping the identity each call assigns. With the mapping
complete, `replace` each imported figure by its renamed copy. This handles references to figures
later in the order without exposing a half-renamed diagram. **Why not** rebuild connectors in the
editing layer: the shapes' fields are public, so it could, but then two crates know a connector's
anatomy, and the editing model is explicit that a command becomes a figure mutation of the diagram
(`Shape::with_stroke` and its siblings), never a rebuild written by the caller layer. **Why not**
precompute the new identities arithmetically and add each figure already renamed: that duplicates
`add`'s counter logic in a second crate, where the two could drift. **Why not** leave outside
references pointing at the destination's numbers, freeze them, or refuse the whole import: a frozen
point does not exist for a figure absent from the source; refusing loses a whole sound import over
one broken connector; and an untouched number could attach an incoming connector to an unrelated
destination figure now or later. The reverse case follows ordinary `add`: a pre-existing destination
reference can start resolving when its missing identity is issued. **Answered by** the maintainer,
when opening and reviewing this branch (2026-12-16).

**D4 — callers derive the assigned identities from the appended figures.**

**Answer:** keep the destination's figure count before `perform`. The remaining tail of `shapes()`
afterwards gives the assigned identities in order; in WASM use `describe().shapes` before and after.
To recover the mapping, also keep the source identities in **parsed drawing order**, filtered by D3,
and pair them with that tail. The destination snapshots alone cannot tell a caller which source
figures were omitted. **Why not** return the mapping from a dedicated method or a special WASM
answer: it would be a second door besides `perform` for one command, and in WASM it would make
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

- [`docs/editing-model.md`](../docs/editing-model.md) §§1–3 and §9: a command can compose diagram
  operations. The `Import` row in §2 specifies retention, drawing order, identity assignment and
  renaming through `add` and `replace`; §5 records `Whole` only for a nonempty result. §7 explains
  how to recover the mapping. The eighth operation, `clear`, belongs to #478.
- [`docs/diagram-model.md`](../docs/diagram-model.md) §9 _Changing a diagram_: the figure mutations
  gain simultaneous reference renaming (rule 2). §4 _Positions_ already governs whether the
  resulting references resolve.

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
}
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
   source identities and the source `next_id` do not carry over. A destination connector naming a
   previously missing identity can now resolve to a newly added figure, just as with `add`.
2. Each imported reference names the new identity assigned to its source target.
   `Shape::with_renamed_references` looks up each original endpoint identity once, using the first
   matching pair. It never looks up the replacement again. It preserves unlisted references,
   absolute endpoints, anchors, `offset`, `out`, terminals and all other fields. Boxes and lines
   come back unchanged.
3. Start with the entire parsed source. Remove a connector if either reference names a figure
   outside the remaining set, even if the destination holds that identity. Repeat until nothing
   drops out. Boxes and lines always survive. Membership, not anchor resolution, decides this:
   connectors referring only to each other survive with renamed references even though connectors
   offer no anchors.
4. One successful import is one step: undo removes exactly the retained figures and restores the
   diagram as it was, counter included; redo restores the exact post-import diagram, including the
   renamed references and the advanced or saturated counter.
5. An import whose retained set is empty — an empty source, or every figure omitted under rule 3 —
   changes nothing: no step is recorded, what was ahead stays ahead (#285), and the WASM answer is
   `null`.
6. A changing import carried out from behind the end of the history discards what was ahead, as
   every changing command does.
7. `affected_by_undo` and `affected_by_redo` answer `Some(Affected::Whole)` for an import step, even
   for a single retained figure; a TUI walk crossing it clears the selection provisionally, per
   #478's D5.
8. The assigned identities are derivable per D4: the retained source figures, in drawing order, pair
   one-to-one with the appended figures. As in `open`, repeated source ids keep their first place
   and last contents. Apply rule 3 after that replacement, never to the raw description array.
9. Only retained figures consume ordinals. Issuing `u16::MAX` leaves the counter there. If no free
   ordinal remains at or above the counter, `Diagram::add` panics, even mid-import. No partial
   session is returned; the caller's original Rust session still holds its diagram and history.
10. WASM requires a plain `diagram` object as in the object form of `open`. Text, arrays, class
    instances and malformed descriptions throw, identifying the offending field, before any edit.
    Even the ignored source `next_id` must be valid. A changing import and each walk over it answer
    `"whole"`; a no-op answers `null` even when the previous step also answered `"whole"`.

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

Connector 2 names a missing figure 7 and drops out. `perform` answers `"whole"`. The destination now
holds Client (1), Server (2), Database (3), Cache (4) and connector (5), with `next_id: 6`. Pairing
the survivors with the appended tail gives `1 → 3`, `3 → 4`, `4 → 5`. Connector 5 runs from 3 to 4:
applying those pairs in sequence to an already renamed endpoint would be wrong.

One undo removes figures 3, 4 and 5 and leaves Client and Server exactly as they were; one redo
brings all three back under 3, 4 and 5. Importing `{"next_id": 2, "shapes": []}`, or a source
holding only the omitted connector, changes nothing and answers `null`.

Two cases distinguish the source from the destination:

- In source order `[connector 8 naming 9, connector 9 naming 7]`, with 7 absent from the source,
  both drop out even if 7 exists in the destination. If 9 names 8 instead, both survive.
- A destination connector 1 names a missing box 2, with `next_id: 2`. Importing one box assigns
  it 2. The existing reference now resolves. Undo makes it unresolved again.

## What proves it

- Diagram tests (rule 2) in `crates/monospace-diagram/src/shape.rs`:
  `with_renamed_references_applies_simultaneous_first_match_and_preserves_other_fields`.
- Editing and history tests (rules 1–9) in `crates/monospace-editing/tests/contract.rs`:
  `import_merges_retained_figures_renames_references_and_undoes_as_one_step`,
  `import_drops_transitive_missing_chains_but_keeps_mutual_connector_cycles`,
  `import_can_resolve_existing_destination_reference_until_undone`,
  `import_handles_forward_references_occupied_counter_and_repeated_source_ids`,
  `import_history_with_clear_noop_and_redo_discard`, and
  `import_at_u16_max_issues_ceiling_and_mid_import_panic_preserves_session`.
- TUI tests (rule 7) in `crates/monospace/src/diagram_state.rs`:
  `walking_an_import_step_clears_selection_drops_sub_mode_and_preserves_view`.
- WASM tests (rules 5–10) in `crates/monospace-wasm/src/lib.rs`:
  `every_command_kind_maps_to_its_command`,
  `import_merges_retained_figures_answers_whole_and_derives_appended_tail`,
  `empty_or_all_omitted_import_answers_null_and_preserves_redo_even_after_whole`, and
  `malformed_import_diagram_is_refused_naming_field`; plus runtime assertions in
  `crates/monospace-wasm/example.ts` checking the DTO fields, `"whole"` and `null` answers, derived
  tail, repeated-id replacement before rule 3, and refusal of text, arrays, class instances, and
  `next_id: 0` while preserving snapshot and redo.

## Open questions

- The deferred multi-figure walk and a several-figures scope, inherited from #478: when a TUI entry
  point first produces a `Whole` step, whether crossing it should restore a selection; and when a
  command first names several figures at once, extending the recorded scope with their identities.
  Neither exists today, so no iteration beyond `One`/`Whole` is recorded.
