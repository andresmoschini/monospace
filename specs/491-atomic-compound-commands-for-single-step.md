---
status: implemented
decided: "#507"
implemented: "#507"
date: 2026-12-27
---

# Atomic compound commands and typed evaluation in monospace-editing

## Why now

Interactive clients such as Monospace Studio and the future TUI need two capabilities that
`Session::perform` alone cannot express cleanly:

1. Executing a sequence of diagram mutations as **one atomic step in the undo history** — replacing
   a diagram (`Clear` followed by `Import`), resizing a box or line from its top or left edge
   (`Move` followed by `Resize`), or moving a multi-shape selection — without manual rollback or
   split history entries.
2. Distinguishing a genuine **no-op** from a **domain rejection** (`Invalid(CommandError)`) and
   **previewing** a command (including a compound batch) against the current diagram without
   mutating the session, cloning history, or serializing the diagram twice to detect whether a
   change occurred.

## Scope

### In

- `Command::Batch { commands: Vec<Command> }` and `pub const MAX_BATCH_DEPTH: usize = 8` in
  `monospace-editing`.
- `CommandError` implementing `std::fmt::Display` and `std::error::Error`, covering every domain
  precondition failure across all 22 command variants.
- `PerformOutcome` and `PreviewOutcome`, together with `Session::try_perform(&self, Command)` and
  `Session::preview(&self, &Command)`.
- Preserving `Session::perform(&self, Command) -> Self` unchanged in signature and behavior for
  existing TUI and CLI callers by delegating to `Session::try_perform`.
- Atomic rollback on batch failure, net-zero batch detection returning `Noop` without adding
  `PartialEq` to `Diagram`, and `Affected` aggregation for batches.
- Model amendments to [`docs/editing-model.md`](../docs/editing-model.md) and contract tests in
  `crates/monospace-editing/tests/contract.rs`.

### Out

- Exposing `Batch`, `PerformResult`, or `PreviewResult` across the WebAssembly boundary (handled in
  the stacked `monospace-wasm` pull request).
- Deriving `PartialEq` or `Debug` on `Diagram` in `monospace-diagram`.
- Changing `Diagram::add` behavior when all ordinals up to `u16::MAX` are occupied.
- TUI keybindings or UI for multi-shape batches (tracked separately by #382, #383, #384).

## The decision

**D1 — `Session::try_perform` and `Session::preview` join `Session::perform`, rather than replacing
`Session::perform` in place.**

**Answer:** add `Session::try_perform(&self, command: Command) -> PerformOutcome` and
`Session::preview(&self, command: &Command) -> PreviewOutcome`, and implement `Session::perform` by
delegating to `try_perform` (returning `session` on `Applied` and `self.clone()` on `Noop` or
`Invalid`). **Why not** change `Session::perform` to return `PerformOutcome`: the TUI and CLI
callers already rely on fluent `session = session.perform(command)` chaining where non-applicable
commands are ignored without error UI, and keeping `perform` avoids churn across unaffected crates.

**D2 — domain rejections are typed (`Invalid(CommandError)`) and distinct from genuine no-ops
(`Noop`).**

**Answer:** classify every command evaluation into `Applied`, `Noop`, or `Invalid(CommandError)`.
Precondition violations (missing shape id, incompatible shape kind, invalid attach target, wrong
endpoint kind for `ResetEndpoint`/`DetachEndpoint`/`SetEndpointLeaving`, unresolved reference on
`DetachEndpoint`, failing batch step, or exceeded batch depth) return `Invalid(CommandError)`.
Applicable commands that produce an equal shape or empty change (zero or saturated delta, `Move` on
a fully attached connector, `Resize` on a box or line already at its floor or along a line's
orthogonal axis, `MoveEndpoint` on an absolute endpoint with zero `by` even when `out` is nonzero,
`Clear` on an empty diagram, `Import` retaining zero shapes, already-at-boundary z-order commands,
or setting an already-equal attribute) return `Noop`. **Why not** keep collapsing rejections and
no-ops into `Option`: callers such as `monospace-wasm` and interactive editors must surface domain
errors distinctly from silent no-ops and avoid double-serializing the diagram to detect changes.

**D3 — a `Batch` whose applied subcommands cancel out to the starting diagram returns `Noop` without
deriving `PartialEq` on `Diagram`.**

**Answer:** track how many subcommands in a `Batch` returned `Applied`. If zero applied (including
an empty `Batch`), return `Noop`. If exactly one applied, return `Applied` in constant time without
comparing diagrams. If two or more applied, compare
`before.shape_count() == after.shape_count() && before.shapes().eq(after.shapes())`; when equal,
return `Noop` and discard `after` (leaving the session, redo branch, and `next_id` untouched). **Why
not** treat any batch with at least one applied subcommand as `Applied`: a cancelling batch such as
`Move(+1, 0)` followed by `Move(-1, 0)` would record a history step that changes nothing, violating
_Steps_ in [`docs/editing-model.md`](../docs/editing-model.md). **Why not** derive `PartialEq` on
`Diagram`: `Diagram` deliberately withholds equality (`docs/editing-model.md`), and comparing
`shape_count()` plus `shapes()` uses only the existing public API.

**D4 — `Affected` for a `Batch` collapses to `Affected::One(id)` only when every applied subcommand
touched that same single shape.**

**Answer:** ignore `Noop` subcommands when computing a batch's `Affected`. If all `Applied`
subcommands produced `Affected::One(id)` for the same `id`, the batch records `Affected::One(id)`;
if two or more distinct identities were touched or any applied subcommand produced
`Affected::Whole`, the batch records `Affected::Whole`. **Why not** always record `Affected::Whole`:
a top-left resize `Batch([Move(id), Resize(id)])` only edits one figure, and recording
`Affected::One(id)` lets undo and redo keep that single figure selected. **Why not** widen
`Affected` to carry a `Vec<ShapeId>`: `Affected` stays `Copy` and consistent across `perform`,
`undo`, and `redo` (see spec #478, D3).

**D5 — nested batches are bounded by `MAX_BATCH_DEPTH = 8` inside `monospace-editing`.**

**Answer:** define `pub const MAX_BATCH_DEPTH: usize = 8;` where the outermost `Batch` runs at depth
`1` and each nested `Batch` increments depth by `1`. Entering a `Batch` at depth greater than `8`
returns `Invalid(CommandError::BatchDepthExceeded)`. **Why not** forbid nesting altogether
(`MAX_BATCH_DEPTH = 1`): allowing bounded nesting lets helpers compose compound commands cleanly.
**Why not** leave nesting unbounded or guard it only in `monospace-wasm`: enforcing the cap in
`monospace-editing` protects every Rust, TUI, CLI, and WASM caller against stack overflow.

## Model slice

- [`docs/editing-model.md`](../docs/editing-model.md) §2 (_The initial set_): add `Batch` to the
  command table and document its sequential, atomic semantics and nesting limit.
- [`docs/editing-model.md`](../docs/editing-model.md) §5 (_Steps_): add typed evaluation (`Applied`,
  `Noop`, `Invalid(CommandError)`), `Session::try_perform`, `Session::preview`, the `Affected` rule
  for `Batch`, and the net-zero `Batch` rule preserving no-step semantics without requiring
  `PartialEq` on `Diagram`.
- [`docs/editing-model.md`](../docs/editing-model.md) §9 (_Properties worth testing_): add the
  atomic rollback, net-zero batch, nesting limit, and preview non-mutation properties.
- No change to [`docs/model.md`](../docs/model.md) or
  [`docs/diagram-model.md`](../docs/diagram-model.md): `Diagram` operations and rendering are
  unchanged.

## Public surface

Signatures only.

```rust
// monospace-editing
pub const MAX_BATCH_DEPTH: usize = 8;

pub enum Command {
    // ... existing 21 variants ...
    Batch {
        commands: Vec<Command>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandError {
    ShapeNotFound(ShapeId),
    IncompatibleShapeKind { id: ShapeId, expected: &'static str },
    InvalidTarget(ShapeId),
    EndpointAlreadyAbsolute { id: ShapeId, end: End },
    EndpointIsReference { id: ShapeId, end: End },
    UnresolvedReference { id: ShapeId, end: End },
    BatchStepFailed { index: usize, error: Box<CommandError> },
    BatchDepthExceeded,
}

impl std::fmt::Display for CommandError { /* ... */ }
impl std::error::Error for CommandError {}

pub enum PerformOutcome {
    Applied { session: Session, affected: Affected },
    Noop,
    Invalid(CommandError),
}

pub enum PreviewOutcome {
    Applied { diagram: Diagram, affected: Affected },
    Noop,
    Invalid(CommandError),
}

impl Session {
    #[must_use]
    pub fn try_perform(&self, command: Command) -> PerformOutcome;

    #[must_use]
    pub fn preview(&self, command: &Command) -> PreviewOutcome;

    #[must_use]
    pub fn perform(&self, command: Command) -> Self;
}
```

## Behavior

1. `Session::try_perform` evaluates `command` against `self.diagram()`. On `Applied`, it truncates
   any redo branch ahead of `position`, pushes one `Step` with the resulting `Diagram`, `command`,
   and `affected`, and returns `PerformOutcome::Applied { session, affected }`. On `Noop` or
   `Invalid(error)`, it records no step and preserves the redo branch.
2. `Session::perform` delegates to `Session::try_perform`, returning `session` on `Applied` and
   `self.clone()` on `Noop` or `Invalid`, preserving existing behavior for TUI and CLI callers.
3. `Session::preview` evaluates `&command` against `self.diagram()` and returns `PreviewOutcome`
   without mutating the session, recording history, or discarding pending redo steps.
4. Every command naming a nonexistent `id` returns `Invalid(CommandError::ShapeNotFound(id))`.
5. Every command targeting an incompatible shape kind returns
   `Invalid(CommandError::IncompatibleShapeKind { id, expected })`: `Resize` on `Connector`
   (`"box or line"`), `RotateLine` on non-`Line` (`"line"`), `SetText` on non-`Box` (`"box"`), and
   `InvertTerminals` / `*Endpoint*` / `Hang` on non-`Connector` (`"connector"`).
6. Endpoint and target preconditions return the matching `CommandError`: `Hang` with a missing or
   `Connector` target returns `InvalidTarget(target)`; `SetEndpointLeaving` on a `Reference`
   endpoint returns `EndpointIsReference { id, end }`; `ResetEndpoint` or `DetachEndpoint` on an
   `Absolute` endpoint returns `EndpointAlreadyAbsolute { id, end }`; `DetachEndpoint` on an
   unresolved `Reference` returns `UnresolvedReference { id, end }`.
7. Applicable commands that leave the diagram unchanged return `Noop` rather than `Invalid`: zero or
   saturated `Move`, `Move` on a `Connector` with two `Reference` endpoints, zero/clamped/
   orthogonal `Resize`, `MoveEndpoint` with unchanged `Absolute` coordinates (ignoring `out`) or
   unchanged `Reference` offset/standoff, setting an equal attribute (`SetStroke`, `SetText`,
   `SetEndpointTerminal`, `SetEndpointLeaving`, `SetEndpointPoint` on an equal `Absolute` end,
   `Hang` on an equal zero-offset/zero-out `Reference`), `ResetEndpoint` already at zero, z-order
   commands already at their boundary, `Clear` on an empty diagram, and `Import` retaining zero
   shapes.
8. `Command::Batch { commands }` evaluates each subcommand sequentially against the intermediate
   diagram produced by the previous one. If any subcommand at index `i` returns `Invalid(err)`,
   evaluation stops immediately and returns
   `Invalid(CommandError::BatchStepFailed { index: i, error: Box::new(err) })` with zero effect on
   the session (atomic rollback).
9. A `Batch` with no `Applied` subcommands (empty or all `Noop`) returns `Noop`. A `Batch` with two
   or more `Applied` subcommands whose resulting diagram has the same `shape_count()` and equal
   `shapes()` in drawing order as the starting diagram returns `Noop` and discards the intermediate
   state.
10. A `Batch` that returns `Applied` records exactly one step in history. Its `Affected` is
    `Affected::One(id)` if and only if every `Applied` subcommand produced `Affected::One(id)` for
    that same `id`; otherwise it is `Affected::Whole`.
11. Nested `Batch` commands are allowed up to `MAX_BATCH_DEPTH` (`8`), where the outermost `Batch`
    has depth `1`. Exceeding depth `8` fails atomically with `CommandError::BatchDepthExceeded`
    (wrapped in `BatchStepFailed` by enclosing batches).
12. `CommandError` formats clear American English messages via `Display` and implements
    `std::error::Error`.

## Examples

_These are expected results, not the record of a run._

### Top-left resize in one undo step

Start with Box 1 at `(4, 4)` sized `6×4`. Run:

```rust
let outcome = session.try_perform(Command::Batch {
    commands: vec![
        Command::Move { id: box_id, by: Delta::from((2, 1)) },
        Command::Resize { id: box_id, by: Delta::from((-2, -1)) },
    ],
});
```

Expected: `PerformOutcome::Applied { session, affected: Affected::One(box_id) }`. Box 1 now stands
at `(6, 5)` sized `4×3`. One `undo()` restores Box 1 to `(4, 4)` sized `6×4` and reports
`Some(Affected::One(box_id))`.

### Replace diagram in one undo step

Start with a diagram holding Box 1. Run
`Command::Batch { commands: vec![Command::Clear, Command::Import { diagram: replacement }] }`.

Expected: `PerformOutcome::Applied { session, affected: Affected::Whole }`. One `undo()` restores
the original diagram with Box 1 and reports `Some(Affected::Whole)`.

### Atomic rollback on failure

Start with Box 1 at `(0, 0)`. Run:

```rust
let outcome = session.try_perform(Command::Batch {
    commands: vec![
        Command::Move { id: box_id, by: Delta::from((5, 0)) },
        Command::Resize { id: missing_id, by: Delta::from((1, 0)) },
    ],
});
```

Expected:
`PerformOutcome::Invalid(CommandError::BatchStepFailed { index: 1, error: Box::new(CommandError::ShapeNotFound(missing_id)) })`.
Box 1 remains at `(0, 0)`, no step is recorded, and any pending redo branch survives.

### Net-zero cancelling batch

Start with Box 1 at `(0, 0)`. Run
`Command::Batch { commands: vec![Command::Move { id: box_id, by: Delta::from((1, 0)) }, Command::Move { id: box_id, by: Delta::from((-1, 0)) }] }`.

Expected: `PerformOutcome::Noop`. No step is recorded and any pending redo branch survives.

### Nesting depth boundary

- A chain of `8` nested `Batch` commands containing `Move { id: box_id, by: Delta::from((1, 0)) }`
  returns `PerformOutcome::Applied { affected: Affected::One(box_id), .. }`.
- A chain of `9` nested `Batch` commands fails atomically with `CommandError::BatchDepthExceeded` at
  the innermost failed step.

## What proves it

All rules are verified by contract tests in `crates/monospace-editing/tests/contract.rs`:

- Rules 1–3: `try_perform_records_step_only_on_applied_and_preserves_redo_on_noop_and_invalid`,
  `perform_delegates_to_try_perform_ignoring_noop_and_invalid`,
  `preview_returns_outcome_without_mutating_session_or_history`.
- Rules 4–7: `try_perform_classifies_missing_id_and_incompatible_shape_kinds_as_invalid`,
  `try_perform_classifies_endpoint_and_target_precondition_failures_as_invalid`,
  `try_perform_classifies_unchanged_applicable_commands_as_noop`,
  `try_perform_classifies_hanging_and_attached_end_noops`,
  `try_perform_classifies_empty_clear_import_and_line_noops`.
- Rules 8–11: `batch_applies_single_target_commands_as_one_undo_step_with_affected_one`,
  `batch_clear_and_import_records_one_whole_step`,
  `batch_across_multiple_shapes_records_affected_whole`,
  `batch_rolls_back_atomically_reporting_failing_index_and_preserving_redo`,
  `batch_empty_all_noop_and_net_zero_cancelling_sequences_return_noop`,
  `batch_allows_depth_eight_and_rejects_depth_nine_atomically`,
  `preview_evaluates_batch_without_mutating_session`.
- Rule 12: `command_error_display_formats_readable_messages_and_implements_error`.

## Open questions

None.
