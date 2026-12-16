---
status: draft
date: 2026-12-16
---

# Clear a diagram in an editing session as one step

## Why now

The web app built on this session (andresmoschini/monospace-studio#15) needs a Clear button and a
generation flow that writes into the live canvas: both start by emptying the diagram the session
already holds, and both depend on this landing together with #473. Today the only ways to that empty
diagram are opening a fresh session, which throws the history away, or removing figures one by one,
which records one step per figure and cannot be given back in a single undo.

What is already settled by #478 and the models: this is a `Command` carried out through
`Session::perform` like every other command, it records exactly one step however many figures it
removes, and clearing an already empty diagram records none (the no-change rule of #285). The
counter question is settled in D2 and the scope distinction in D3: today every command touches
either one figure or every figure, and a clear is the first of the second kind. The recorded scope
is also #473's question, settled in D3 and D4 below so the import inherits it.

## Scope

### In

- An eighth operation of the diagram, `Diagram::clear`, that empties the diagram (D1).
- `Command::Clear` in `monospace-editing`, carried out through `Session::perform` and becoming that
  operation; one recorded step on a diagram that held figures, none on one that was already empty.
- A generalized `affected` on `Step` and on `Session::affected_by_undo` / `affected_by_redo`,
  recording the scope of what the command touched — one figure, or every figure — rather than always
  naming one identity (D3).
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
- Rescuing the `u16` identity ceiling. `clear` preserves the counter, so the existing refusal when
  no ordinal is left stands unchanged.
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

**Answer:** the counter stands where it was. A cleared diagram serializes with the `next_id` it held
(`{"next_id": N, "shapes": []}`), and the next figure added takes the first ordinal at or after `N`.
**Why not** reset to 1, as opening a new diagram would: the identities a clear removes are still
named by the steps behind it in the same history, so reissuing them to new figures makes one ordinal
name two different figures within one session's walk — the sequence _clear, add, undo, undo_ would
restore the old figures under the same identities the post-clear figure held. That is the reuse
_Identity_ in [`docs/diagram-model.md`](../docs/diagram-model.md) rules out when it states that the
identity `add` gives is one the diagram has not handed out before, and it is the reason `remove`
does not touch the counter. Fresh numbering stays available the explicit way: open a new session,
which is a new history rather than a step in this one. **Answered by** the maintainer, in the
conversation that opened this branch (2026-12-16).

**D3 — what a step records as affected, distinguishing one figure from every figure.**

**Answer:** a step records an `Affected`: `One(ShapeId)` when its command touched one figure, or
`Whole` when it touched every figure of the diagram it operated on. `Session::affected_by_undo` and
`affected_by_redo` answer that recorded scope under the existing outer "no step" answer, so undo and
redo name the same scope for the step crossed. `Affected` derives `Clone`, `Copy`, `Debug`,
`PartialEq` and `Eq`: with no collection scope today, a step stores a scope, never a list.

Today every command touches either one figure or every figure, so no array is recorded yet. A clear
touches every figure the diagram held, and an import touches every figure of the diagram it is
handed. Neither needs its affected answer to enumerate identities — the caller that cleared already
held the diagram, and the caller that imported is handed the assigned identities by the import's own
answer in #473, which is a different question from what a walk over the history selects. A future
command naming a subset — deleting five selected figures together, when such a command exists — will
extend the recorded scope then; designing that extension is later work (see _Open questions_), and
nothing here forecloses it. **Why not** keep recording one `ShapeId` and answer the first or last
figure a clear touched: the answer would pretend the step touched one figure, and on a redo of a
clear that figure is named only to be absent. **Why not** enumerate every figure a clear touched: it
records, at walk time, a list the clear's caller already had and that the walk itself must not
select from (D5). **Why not** record nothing for a whole-diagram step: "no step" and "a step that
touched everything" become the same answer, and the WASM surface could not tell a successful clear
from a no-op (D4). This decision is also #473's: an import's scope is every figure of its source
diagram exactly as a clear's is every figure of the current one, so the spelling settled here is the
one the import inherits, without deciding it again there. **Answered by** the maintainer, in the
conversation that opened this branch (2026-12-16).

**D4 — what the WASM `perform`, `undo` and `redo` answer for each affected scope.**

**Answer:** `perform`, `undo` and `redo` answer `number | "whole" | null`: the id for the one-figure
scope, the string `"whole"` for the every-figure scope, and `null` only when no step was recorded.
`index.d.ts` spells the three answers exactly so.

Today each answers the single affected figure's id or `null` when nothing was recorded, and
`index.d.ts` spells that `number | null`; the one-figure answer is unchanged, and the every-figure
answer is a distinct value that is neither `null` nor an enumeration — the `"whole"` spelling has
precedent in the facade's string spellings. **Why not** answer a clear with `null` like a no-op: the
facade's own contract is that `null` means nothing was recorded, and the studio's Clear button reads
the answer to know the clear landed. **Why not** answer every figure's id: for the scope reasons in
D3, and because on undo the ids are readable from the restored diagram itself. `add`, the
convenience method beside `perform`, is not in question: it hands back the one identity it assigns,
as it does today. **Answered by** the maintainer, in the conversation that opened this branch
(2026-12-16).

**D5 — what a TUI history walk does with an every-figure step.**

**Answer:** postponed, with a provisional rule for this change: a walk crossing an every-figure step
clears the selection and drops any active sub-mode, exactly as a walk does today when the figure it
touched is gone. A walk has never produced a multi-figure selection: it collapses to the one figure
its step touched, or to none (#299, #378), and a step whose scope is every figure has no one figure
to collapse to. The definitive behavior for such a step is deferred until a caller first produces
one in the TUI — a Clear or Import entry point — because no every-figure step is reachable there
today. **Why not** decide that behavior now by selecting every figure the resulting diagram holds:
that would make undoing a clear restore the drawing with all of it selected, a selection no walk has
ever produced, and it would have to be designed as its own behavior rather than grown into by a
signature change. **Why not** select the first figure: arbitrary, and no other walk answer picks a
member. The one/every distinction is recorded now (D3) precisely so that the deferred walk can be
designed later without redesigning what a step records; what is postponed is the selection behavior,
not the recording. **Answered by** the maintainer, in the conversation that opened this branch
(2026-12-16).

## Model slice

- [`docs/diagram-model.md`](../docs/diagram-model.md) §9 _Changing a diagram_: the seven changes
  become eight, with `clear` added to the table and a paragraph stating that it empties shapes and
  order and does not touch the counter. §3 _Identity_ needs no new sentence: the rule that `add`
  never hands out an ordinal before already decides D2, and §9 now cites it for `clear` as `remove`
  does. §10 _Properties worth testing_ gains the clear-then-add case of rule 6 below.
- [`docs/editing-model.md`](../docs/editing-model.md): §1 and §2 stop counting seven operations and
  gain the `Clear` row in the initial-set table with its no-op rule; §5 _Steps_ rewords the affected
  figure as the figures the command touched (per D3) and keeps "recorded, not derived"; §9
  _Properties_ updates the affected and seven-operations entries to include `clear`.
- [`docs/application-model.md`](../docs/application-model.md) §3 _The state_ and §4 _The action
  model_: the walk sentences ("selects the figure its step touched", collapsing to one member) gain
  the every-figure case of D5 — the selection clears — with sub-mode dropping unchanged.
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

A successful clear answers `"whole"`, not with the figure identities it removed and not with `null`;
clearing an empty diagram records no step and answers `null`, as every no-op does today (#285).

## Behavior

1. `Diagram::clear` empties the shapes and the order and preserves `next_id`: clearing a diagram
   holding figures under `next_id` `N` hands back an empty diagram whose `next_id()` is `N`, and
   clearing an empty diagram hands back a diagram equal to it, counter included.
2. `Command::Clear` through `Session::perform` records exactly one step: one undo restores the
   diagram whole — same figures, same drawing order, connectors still hanging from the figures they
   hung from, because the step before holds that diagram, not a reconstruction — and one redo
   empties it again.
3. Clearing an already empty diagram changes nothing: no step is recorded, what was ahead of the
   position stays ahead (#285), and the WASM `perform` answers `null`.
4. A clear that removes figures, carried out from behind the end of the history, discards what was
   ahead, as every changing command does.
5. The first figure added after a clear continues the numbering: on a diagram cleared at `next_id`
   `N`, `add` issues `N` (stepping over taken ordinals as it always does), never 1.
6. Identities never repeat across a clear within one history: clear, add, undo the add, undo the
   clear — the restored figures hold their pre-clear identities, the post-clear figure held a later
   one, and redoing both steps brings each back under its own. No state in the walk holds two
   figures under one identity, and no identity names two different figures in the walk.
7. The affected answer of a step records its scope — one figure, or every figure — recorded when the
   step was made (per D3 for the spelling). The every-figure scope names no identities. Asking
   before undo and before redo names the same scope for the step being crossed.
8. A TUI walk crossing an every-figure step clears the selection and drops any active sub-mode (D5).
9. The description of a cleared diagram is `{"next_id": N, "shapes": []}` with the preserved `N`;
   opening it reproduces an empty diagram that continues the numbering where the cleared one stood.
10. Nothing else changes: the diagram operations keep their silence for missing figures, `add` keeps
    refusing by panic when no ordinal is left, and `clear` at `next_id` `u16::MAX` neither wraps nor
    resets.

## Examples

_None of this has been observed: it is what the acceptance list checks, not the record of a run, and
the WASM answers await D4._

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

One undo gives back the first description byte for byte — the connector still hung from Box 1, not
frozen at its resolved point, because no removal ever ran over it. One redo empties again.

Clearing the empty diagram records nothing: `perform({ kind: "clear" })` on the second description
above answers `null`, `canUndo()` is unchanged by it, and a step that was ahead of the position can
still be redone.

The numbering continues. Into the cleared diagram, adding a box is issued id `3`, not `1`. Undoing
that add and then the clear restores Box 1 and Connector 2; redoing both brings the new box back as
id `3`. At no point in the walk does id `3` name the connector, nor id `1` the new box.

## What proves it

None yet. The tests do not exist; the building stage names the test that holds each rule in
`## Behavior`, and a rule with no test named against it is unfinished.

## Open questions

- How #473's spec cites this one's D3/D4 as settled practice: settled here, cited there, so the
  import does not re-litigate the affected spelling. The import's own answer — the assigned
  identities it hands back — remains #473's to decide and is not this scope.
- The deferred walk of D5, and a `Several` scope: when a TUI entry point first produces an
  every-figure step — a Clear or Import menu entry — whether crossing it should restore a
  multi-figure selection; and when a command first names several figures at once (for example
  deleting a selected subset together), extending the recorded scope with their identities and
  designing its walk. Neither exists today, so no array is recorded now. D3 records the one/every
  distinction; D5's provisional clear-the-selection rule holds until those designs exist.
