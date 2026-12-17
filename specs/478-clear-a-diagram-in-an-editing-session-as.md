---
status: implemented
decided: "#485"
implemented: "#487"
date: 2026-12-16
---

# Clear a diagram in an editing session as one step

## Why now

The web app (andresmoschini/monospace-studio#15) needs to empty the live canvas and restore it in
one undo. Opening a fresh session throws away the history; removing figures one by one records a
step per figure. The Clear button needs this command alone. Generation follows it with an import
(issue #473), a separate step that inherits the recorded scope and WASM answers defined here.

## Scope

### In

- An eighth operation of the diagram, `Diagram::clear`, that empties the diagram (D1).
- `Command::Clear` in `monospace-editing`, carried out through `Session::perform` and becoming that
  operation; one recorded step on a diagram that held figures, none on one that was already empty.
- A generalized `affected` on `Step` and on `Session::affected_by_undo` / `affected_by_redo`,
  distinguishing a command with one target from a whole-diagram command (D3).
- The WASM `MonospaceSession` command union gaining `{ kind: "clear" }`, and its `perform` / `undo`
  / `redo` answers adopting the spelling D4 settles.
- The TUI walk adapting to the generalized `affected` signature (D5). No Clear entry point is added
  to the TUI.
- Model amendments named under _Model slice_, and native tests plus runtime assertions in
  `crates/monospace-wasm/example.ts` holding every rule under _Behavior_.

### Out

- Resetting `next_id` or otherwise restarting the numbering. Opening a new session remains the way
  to begin again with no history and fresh identities (D2).
- A menu entry or keybinding for Clear in the TUI. It is a later caller, as with #473.
- A new `Session` method beside `perform`, or a caller loop of `Remove` commands recording one step
  per figure.
- Changing `add` at the `u16` ceiling or reserving identities across history snapshots.
- Any change to the description format. An empty diagram with a preserved counter is already
  representable, and reopening it is already defined.

## The decision

**D1 — `Clear` becomes a new, eighth operation of the diagram, rather than a composition written in
the editing layer.**

**Answer:** `Diagram::clear(&self) -> Self` joins the changes of _Changing a diagram_ in
[`docs/diagram-model.md`](../docs/diagram-model.md): it empties the shapes and the order and hands
back the empty diagram. `Command::Clear` becomes it. **Why not** build the empty diagram in
`Command::apply_to` out of `Diagram::numbered_from` with the current counter: that repurposes the
seeding constructor for descriptions as a mutation, and reaches the diagram by a way other than its
own operations, which [`docs/editing-model.md`](../docs/editing-model.md) rules out. **Why not**
loop `Diagram::remove` over every figure: each removal freezes the references that hang from the
removed figure into results that are themselves about to vanish, so the clear would do that work _n_
times to reach a state that has no references left to freeze. **Answered by** the maintainer, in the
conversation that opened this branch (2026-12-16).

**D2 — `clear` preserves `next_id`; it does not reset the numbering to 1.**

**Answer:** preserve the exact counter, as `remove` does. With no occupied identities left, the next
`add` issues that number. Uniqueness is within a diagram, not across snapshots: `add_under` can
place a figure at the counter without advancing it, and the counter saturates at `u16::MAX`. Undo
and redo restore snapshots, so even a reused ordinal identifies only one figure in each state. **Why
not** reset to 1: that would restart ordinary numbering in the middle of an editing session. **Why
not** advance past the largest removed identity: an explicitly numbered figure would consume free
ordinals below it, and there is no successor to `u16::MAX`. Neither alternative preserves the
numbering the caller supplied. **Answered by** the maintainer when opening and reviewing this branch
(2026-12-16).

**D3 — a step records the command's scope, not a count of changed figures.**

**Answer:** `Affected::One(ShapeId)` names the command's single target. `Affected::Whole` marks a
whole-diagram command, even a clear of one figure or an import retaining just one. Removing a box
still names only the box, even if removal freezes several connector ends. The two history queries
answer the recorded scope of the step about to be crossed, or `None` at the corresponding boundary.
**Why not** pick the first or last figure: neither is the target of a clear. **Why not** enumerate
identities: a clear's caller can read them before the command; an import's caller can derive the
assigned identities from the appended figures (issue #473, D4). Neither walk needs a list (D5).
**Why not** record nothing: the caller could not distinguish a whole-diagram step from the end of
the history. **Answered by** the maintainer, in the conversation that opened this branch
(2026-12-16).

**D4 — what the WASM `perform`, `undo` and `redo` answer for each affected scope.**

**Answer:** `perform`, `undo` and `redo` answer `number | "whole" | null`: the id for `One`,
`"whole"` for `Whole`, and `null` when the call recorded or crossed no step. Widen both the types
and the contract in `index.d.ts`: callers expecting only `number | null` must now handle the string.
`add` still returns the assigned number. **Why not** answer `null` for clear: the studio needs to
distinguish success from a no-op. **Why not** return an array: the recorded scope carries no list
(D3), and the restored diagram already supplies the identities on undo. **Answered by** the
maintainer, in the conversation that opened this branch (2026-12-16).

**D5 — what a TUI history walk does with a whole-diagram step.**

**Answer:** crossing a `Whole` step clears the selection and drops any active sub-mode. This rule is
provisional until the TUI gains a Clear or Import entry point. **Why not** select everything: a walk
currently selects one figure or none (issues #299 and #378), and an import would also select
unrelated figures already in the destination. **Why not** select the first figure: nothing in the
command distinguishes it. **Answered by** the maintainer, in the conversation that opened this
branch (2026-12-16).

## Model slice

- [`docs/diagram-model.md`](../docs/diagram-model.md) §§3 and 9: qualify the claim that `add` never
  reissues an ordinal. The existing counter stops at `u16::MAX`; `add` refuses only when every
  ordinal from the counter up is occupied. Add `clear` as the eighth operation, alongside `add` as
  an operation taking no target identity. §10 gains the counter cases in rules 5, 6 and 10.
- [`docs/editing-model.md`](../docs/editing-model.md): update the seven-operation references in the
  introduction and §§1, 2, 4, 6 and 9. Add `Clear` and its no-op rule to §2; §§5 and 9 record the
  scope and the distinction between `Whole` and a missing step.
- [`docs/application-model.md`](../docs/application-model.md) §§3, 4 and 7: extend the selection
  rule and its properties to cover walking a `Whole` step (D5).
- No change to [`docs/model.md`](../docs/model.md): nothing here reaches the buffer or a figure's
  drawing.

## Public surface

Signatures only.

```rust
// monospace-diagram
impl Diagram {
    pub fn clear(&self) -> Self;
}

// monospace-editing
pub enum Command {
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Affected {
    One(ShapeId),
    Whole,
}

impl Session {
    pub fn affected_by_undo(&self) -> Option<Affected>;
    pub fn affected_by_redo(&self) -> Option<Affected>;
}
```

```ts
export type Command =
  | /* … unchanged arms … */
  | { kind: "clear" };

export class MonospaceSession {
  perform(command: Command): number | "whole" | null;
  add(shape: ShapeInput): number; // unchanged
  undo(): number | "whole" | null;
  redo(): number | "whole" | null;
  // open, canUndo, canRedo, serialize, describe, render, footprint: unchanged
}
```

## Behavior

1. `Diagram::clear` empties the shapes and the order and preserves `next_id`: clearing a diagram
   holding figures under `next_id` `N` hands back an empty diagram whose `next_id()` is `N`, and
   clearing an empty diagram preserves its counter too. The input diagram is unchanged.
2. On a nonempty diagram `Session::perform(Command::Clear)` records exactly one step. One undo
   restores the same figures, identities, drawing order, references and counter. One redo empties it
   again. WASM answers `"whole"` for all three calls, even for a diagram holding just one figure.
3. Clearing an already empty diagram changes nothing: no step is recorded, what was ahead of the
   position stays ahead (#285), and the WASM `perform` answers `null` even when the step immediately
   behind the position was itself a clear.
4. A clear that removes figures, carried out from behind the end of the history, discards what was
   ahead, as every changing command does.
5. After clearing at `next_id` `N`, the first `add` issues `N`, even if `N` was 1 or was occupied by
   a caller-supplied figure before the clear.
6. In the sequence clear, add, undo, undo, redo, redo, each walk restores the exact snapshot on that
   side of the step. If the old and new figures share an ordinal, they never coexist and neither
   replaces the other in a stored snapshot.
7. Both queries answer `Some(Affected::Whole)` for clear, `Some(Affected::One(id))` for existing
   single-target commands (including both `Command::Add` and `Session::add`), and `None` if there is
   no step in the requested direction. WASM maps these to `"whole"`, the number and `null`,
   respectively. Undo and redo report the same scope for the same step.
8. A TUI walk crossing `Whole` clears selection. Crossing `One(id)` selects that figure if present
   and nothing otherwise. Both end any active sub-mode and preserve the view. A walk with no step
   leaves selection and sub-mode alone.
9. The description of a cleared diagram is `{"next_id": N, "shapes": []}` with the preserved `N`;
   opening it reproduces an empty diagram that continues the numbering where the cleared one stood.
10. Clearing at `u16::MAX` leaves that counter in place. The first `add` can issue `u16::MAX` and
    leaves the counter there. Another `add` while it is occupied panics, as it does today.

## Examples

_These are expected results, not the record of a run._

Clearing a diagram whose connector hangs from its box. Before, with the connector attached to Box
1's right side:

```json
{
  "next_id": 3,
  "shapes": [
    {
      "kind": "box",
      "id": 1,
      "at": { "x": 0, "y": 0 },
      "size": { "width": 4, "height": 3 },
      "stroke": "light"
    },
    {
      "kind": "connector",
      "id": 2,
      "from": {
        "at": { "kind": "reference", "shape": 1, "anchor": "right" },
        "terminal": { "kind": "arm" }
      },
      "to": {
        "at": { "kind": "point", "x": 9, "y": 1 },
        "leaving": "right",
        "terminal": { "kind": "arm" }
      },
      "stroke": "light"
    }
  ]
}
```

After `perform({ kind: "clear" })`, the description is the empty one with the counter preserved:

```json
{ "next_id": 3, "shapes": [] }
```

Save `serialize()` before clearing. The clear, undo and redo each answer `"whole"`. Immediately
after undo, `serialize()` matches the saved text byte for byte, including the reference to Box 1.
Compare canonical output with canonical output: the input above omits the default `offset`.

Clearing the empty diagram records nothing: `perform({ kind: "clear" })` on the second description
above answers `null`, `canUndo()` is unchanged by it, and a step that was ahead of the position can
still be redone.

Adding a box to that cleared diagram gives it id `3`. Here is the boundary case instead: open a
diagram with a single box explicitly placed under id `1` and `next_id: 1`.

| Call             | WASM answer | Diagram afterwards | `next_id` |
| ---------------- | ----------- | ------------------ | --------- |
| `perform(clear)` | `"whole"`   | empty              | 1         |
| `add(line)`      | `1`         | line 1             | 2         |
| `undo()`         | `1`         | empty              | 1         |
| `perform(clear)` | `null`      | empty              | 1         |
| `undo()`         | `"whole"`   | box 1              | 1         |
| `redo()`         | `"whole"`   | empty              | 1         |
| `redo()`         | `1`         | line 1             | 2         |

## What proves it

- Diagram tests (rules 1, 5, 10) in `crates/monospace-diagram/src/diagram.rs`:
  `clear_empties_shapes_and_order_preserving_counter_and_input`,
  `add_after_clear_issues_preserved_counter_including_freed_ordinal`,
  `clear_at_u16_max_frees_ceiling_for_one_add`, and `second_add_after_clear_at_u16_max_panics`.
- Editing tests (rules 2–7) in `crates/monospace-editing/tests/contract.rs`:
  `each_command_becomes_one_of_the_diagrams_eight_operations`,
  `clear_on_nonempty_diagram_records_one_whole_step_and_restores_on_undo`,
  `clear_on_empty_diagram_records_no_step_and_preserves_redo`,
  `clear_on_nonempty_diagram_from_behind_end_discards_redo`,
  `clear_add_walk_restores_each_snapshot_when_ordinal_is_reused`, and
  `affected_scope_distinguishes_one_from_whole_and_boundaries`.
- TUI tests (rule 8) in `crates/monospace/src/diagram_state.rs`:
  `walking_a_whole_step_clears_selection_drops_sub_mode_and_preserves_view`.
- WASM tests (rules 2–7, 9) in `crates/monospace-wasm/src/lib.rs`:
  `every_command_kind_maps_to_its_command`,
  `clear_records_whole_restores_canonical_description_and_preserves_counter`,
  `clear_of_empty_diagram_is_a_no_op_and_clear_of_nonempty_discards_redo`, and
  `clear_add_walk_table_answers_exact_scopes_and_counters`; plus runtime assertions in
  `crates/monospace-wasm/example.ts` exercising the boundary table, canonical restoration, reopen
  numbering, and redo discard.

## Open questions

- When the TUI first offers Clear or Import, should a walk restore a multi-figure selection? D5
  applies until then.
- When a command first targets a subset, how should the step record those identities and what should
  a walk select?
