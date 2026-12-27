# The editing model

**Status:** Design intent, with one slice implemented. What §1 through §7 describe is
[`monospace-editing`](../crates/monospace-editing), and
[`specs/197-an-editing-layer-above-the-diagram-model.md`](../specs/197-an-editing-layer-above-the-diagram-model.md)
is the specification that slice was built against. §8 _Deliberately unresolved_ and §10 _Open
questions_ are what a later change answers. Amend this document when reality contradicts it, and say
so in the commit.

**Created:** 2026-10-10

This document describes the layer above [the diagram model](diagram-model.md): the things a caller
means to do to a diagram, and what holds one while it is being changed and how any state already
seen is given back. [`diagram-model.md`](diagram-model.md) owns what a diagram is and the eight
operations it answers to, and it is deliberately not extended here — the two layers are separate
crates and separate documents for the same reason. A diagram is a value: it is constructed, copied,
drawn and dropped. This layer is a live thing that contains one.

What this document does not describe: what is selected, what is on the screen, how a diagram is read
from a file or written to one, and anything about a terminal. Those are layers above or beside this
one, and none of them is known here — the one exception is the screen, which
[the application model](application-model.md) describes. The file format is the first of them:
[`monospace-description`](../crates/monospace-description) reads a diagram in and knows nothing of
what a session is, and this layer knows nothing of it — the two hang off
[`monospace-diagram`](diagram-model.md) and neither depends on the other.

## 1. Vocabulary

| Term       | Meaning                                                                                    |
| ---------- | ------------------------------------------------------------------------------------------ |
| `Diagram`  | Shapes in an order, drawable, changeable; the source of truth, and a value                 |
| `Command`  | One thing a caller means to do to a diagram                                                |
| `Session`  | A diagram being edited, the steps behind and ahead of it, and a position among them        |
| `Step`     | One entry in a session's history: the diagram as it was left, and the command that left it |
| `Position` | How far along its history a session is; how many steps a caller may still have given back  |

**A command is not one of the diagram's eight changes, and the two words are kept apart on
purpose.** A change is an operation the diagram answers to; a command is a meaning a caller means.
Several commands become one change, one change answers to meanings that are not the same, and a
command such as `Import` can compose several of the diagram's operations into one step — which is
the whole of §2.

## 2. A command means something the diagram does not name

The diagram has eight operations and they are complete: nothing else changes a diagram. They are
also **coarse**, and coarseness that costs nothing in a diagram costs something here, because a
caller is not the diagram. `replace` is one operation serving several meanings — a figure displaced,
a figure resized, a figure's stroke changed, a figure's text changed, a figure's kind changed — and
a caller who drags a figure and a caller who drags its border mean different things and did
different work.

So a command carries **its own fields rather than a finished shape**:

```rust
Command::Replace(ShapeId, Shape)   // "here is the figure it is now"
Command::Move { id, by: Delta }    // "move it by this"
Command::Resize { id, by: Delta }  // "resize it by this"
```

The first restates the diagram's operation and throws away what the caller knew. The second and
third keep the delta, which is the thing a person reading a list of them would recognize — and the
thing a script would have to write either way, since a line of a script is made of meanings and not
of a blob handed to a method.

**Each command says which operation or sequence of operations it becomes.** That mapping is the
layer's work and it is not free: a command that re-strokes knows how to rebuild the figure at
another stroke (`replace` with `Shape::with_stroke`), a command that resizes knows how to rebuild a
figure at another size (`replace` with `Shape::resized_by`) and rejects a connector as an
incompatible shape kind, and `Import` composes `add` and `replace` (with
`Shape::with_renamed_references`) so a merged drawing lands as one step. The diagram never has to
answer those questions, because it is handed the finished figures and never asks what became of
them.

### The initial set

The set is **open**, and a command added to it is additive: the session already does whatever a
command says, and one more meaning is one more arm.

| Command                                     | What it means                                                            | The change it becomes                            |
| ------------------------------------------- | ------------------------------------------------------------------------ | ------------------------------------------------ |
| `Move { id, by }`                           | the figure goes so much, along each axis                                 | `replace` with it displaced                      |
| `Resize { id, by }`                         | the figure becomes so much wider and taller, or a line longer or shorter | `replace` with it resized                        |
| `RotateLine { id }`                         | a line's orientation is toggled between horizontal and vertical          | `replace` with `Shape::with_rotated_orientation` |
| `SetStroke { id, stroke }`                  | figure cells are drawn in another stroke                                 | `replace` with `Shape::with_stroke`              |
| `SetText { id, text }`                      | a box's text is replaced with this block, or taken out                   | `replace` with `Shape::with_text`                |
| `InvertTerminals { id }`                    | a connector's terminals are swapped                                      | `replace` with `Shape::with_inverted_terminals`  |
| `MoveEndpoint { id, end, by, out }`         | an endpoint's offset or coordinates and standoff are adjusted            | `replace` with `Shape::with_endpoint_moved`      |
| `ResetEndpoint { id, end }`                 | an endpoint's offset and standoff are reset to zero                      | `replace` with `Shape::with_endpoint_reset`      |
| `SetEndpointTerminal { id, end, terminal }` | an endpoint's terminal style is set                                      | `replace` with `Shape::with_endpoint_terminal`   |
| `DetachEndpoint { id, end }`                | an attached endpoint is detached to open canvas                          | `replace` with `Shape::with_endpoint_detached`   |
| `SetEndpointLeaving { id, end, leaving }`   | a detached endpoint's leaving direction is set                           | `replace` with `Shape::with_endpoint_leaving`    |
| `SetEndpointPoint { id, end, at, leaving }` | an endpoint is set to an absolute point                                  | `replace` with `Shape::with_endpoint_point`      |
| `Hang { id, end, target, anchor }`          | one end of a connector hangs from a figure's side                        | `replace` with `Shape::with_endpoint_attached`   |
| `Forward { id }`                            | one place toward the front of the order                                  | `forward`                                        |
| `Backward { id }`                           | one place toward the back of the order                                   | `backward`                                       |
| `ToFront { id }`                            | to the front of the order                                                | `to_front`                                       |
| `ToBack { id }`                             | to the back of the order                                                 | `to_back`                                        |
| `Add { shape }`                             | a shape is added to the diagram                                          | `add`                                            |
| `Clear`                                     | the diagram is emptied, preserving the counter                           | `clear`                                          |
| `Import { diagram }`                        | retained figures appended in one step                                    | `add`, then `replace`                            |
| `Remove { id }`                             | the figure is taken out                                                  | `remove`                                         |
| `Batch { commands }`                        | subcommands run in order as one atomic step                              | each subcommand's own change                     |

The commands above are what [`docs/model.md`](model.md) calls _The initial set_ for shapes: enough
to work with, and no promise that this is the final number. `Hang` is the one that shows what the
layer is for — it reads the connector that is there, keeps what it does not change, attaches an
endpoint to a figure's side with zero offset and standoff, and re-attaches an already-attached
endpoint to the new side, which is logic a caller otherwise writes and gets subtly wrong.

`Move` asks the shape to displace itself by `by`. A box or a line moves through its own position; a
**connector moves through its fixed endpoints only**, leaving every attached endpoint exactly where
it hangs, so a half-attached connector stretches, one whose endpoints are both attached comes back
equal and records no step (#285), and an attached endpoint is moved by `MoveEndpoint` instead.

`Add` places a new figure at the front of the drawing order via the diagram's `add` operation. When
the caller needs the assigned `ShapeId` immediately (for instance to select the newly created figure
in an interactive editor), `Session::add(&self, shape) -> (Session, ShapeId)` performs the addition,
records the step, and returns the assigned identity alongside the advanced session.

`Clear` empties the diagram via `Diagram::clear`, preserving the counter, and records one step with
`Affected::Whole` when the diagram held figures. Clearing an already empty diagram changes nothing
and records no step, leaving what was ahead of the position ahead (#285).

`Import` parses nothing: the caller hands over a `Diagram`, and the retained figures are appended in
their source drawing order under fresh identities from the destination's counter, with references
among them renamed to the new identities. Connectors naming a figure outside the retained set are
omitted, and an empty retained set changes nothing and records no step. A successful import records
one step with `Affected::Whole`.

`InvertTerminals` asks the shape to swap `from.terminal` and `to.terminal` while preserving
attachments and coordinates, and records no step when both endpoints carry identical terminals or
when the shape is not a connector (#285).

`RotateLine` asks the shape to toggle its `orientation` between `Orientation::Horizontal` and
`Orientation::Vertical` via `Shape::with_rotated_orientation`, keeping `at`, `len`, and `stroke`
unchanged. It records one step when applied to a line, and records no step when `id` is a box, a
connector, or nonexistent (#285).

`MoveEndpoint` asks the shape to move the targeted endpoint (`End::From` or `End::To`) by `by` and
adjust standoff by `out`. On an attached endpoint, `offset` is grown by `by` on both axes and
standoff `out` is adjusted using saturating arithmetic; on an absolute endpoint, position `at` is
displaced by `by` and `out` is ignored. A move with zero delta and zero out that produces an equal
shape value records no step (#285).

`ResetEndpoint` asks the shape to reset `offset` and `out` to zero on the targeted endpoint
(`End::From` or `End::To`). It records one step when either field was non-zero, and records no step
when both fields were already zero or when the targeted endpoint is absolute (#285).

`SetEndpointTerminal` asks the shape to replace the terminal on the targeted endpoint (`End::From`
or `End::To`) with `terminal`. It updates only `endpoint.terminal`, leaving anchor attachments,
offset, and relative standoff `out` untouched. It records one step when the terminal changed, and
records no step when the endpoint already carried the chosen terminal or when `id` is not a
connector (#285).

`DetachEndpoint` asks the shape to detach the targeted attached endpoint (`End::From` or `End::To`)
into an absolute canvas position frozen at its resolved coordinates with
`reference.anchor.leaving()`. It records one step when an attached endpoint resolves and detaches,
and records no step when the endpoint is already absolute, does not resolve in `diagram`, or when
`id` is not a connector (#285).

`SetEndpointLeaving` asks the shape to replace the departure direction on the targeted endpoint
(`End::From` or `End::To`) with `leaving`. It updates `leaving` only when the endpoint is detached
(`EndpointAt::Absolute`), leaving its position, terminal style, and the other endpoint untouched. It
records one step when `leaving` changed, and records no step when the endpoint already carried the
direction or when the targeted endpoint is attached (#285).

`SetEndpointPoint` asks the shape to set the targeted endpoint (`End::From` or `End::To`) to the
absolute point `at` via `Shape::with_endpoint_point`, with `leaving` as the new departure direction
or, when `None`, the direction the endpoint already leaves in. An attached endpoint becomes an
absolute point even when `at` is the cell it resolved to, so converting a reference records a step
and rescues a reference the diagram cannot resolve; the terminal style and the other endpoint are
preserved. It records one step when the shape changed, and records no step when an absolute endpoint
already stands at `at` with the same leaving direction or when `id` is not a connector (#285).

`Hang` asks the shape to attach the targeted endpoint (`End::From` or `End::To`) to `target` at
`anchor` via `Shape::with_endpoint_attached`. It applies whether the endpoint is detached
(`EndpointAt::Absolute`) or already attached: the endpoint becomes a reference to `target` at
`anchor` with zero `offset` and zero `out`, replacing any previous target, anchor, offset and
standoff in one step, leaving its terminal style and the other endpoint untouched. It records one
step when the endpoint changes, and records no step when the targeted endpoint already hangs from
the same `(target, anchor)` with zero offset and standoff, when `target` is absent from the diagram,
when `target` is a connector, or when the result produces an equal shape (#285).

`Backward`, `ToFront` and `ToBack` are the same mapping at the other end and at the absolute scale:
each asks the diagram whether the figure would move and hands back `Noop` when it would not, so a
figure already at the front or the back records no step (#285).

`Batch { commands }` evaluates each subcommand in order against the diagram the previous one left,
and records the final diagram as one step. If any subcommand at index `i` is `Invalid`, the whole
batch is invalid with `BatchStepFailed { index: i, error }` and the session is untouched (atomic
rollback). A batch whose applied subcommands cancel out to the starting diagram is `Noop`, and
nesting beyond `MAX_BATCH_DEPTH = 8` (with the outermost batch at depth 1) fails atomically with
`BatchDepthExceeded`. Its `Affected` is `One(id)` only when every applied subcommand touched that
same single figure and `Whole` otherwise; `Noop` subcommands are ignored when accumulating it.

## 3. A command operates on the session

**A command is given the session, not the diagram.** That is what lets a command decide what a step
is, because only the caller knows that what it was asked to do was one gesture and not several: a
figure dragged across the screen is one thing to the person dragging it and many displacements to
the diagram.

This is why the history does not need a rule that guesses. A rule reading a run of operations would
have to tell one drag from a hundred nudges of the same figure, and **the two produce the same
operations** — nothing in them says which happened. A command is the intent rather than the trace of
it, so the question is asked of something that knows the answer. What the session does with the
answer is §5, and what it does today is also §5.

**A command still changes nothing the caller did not ask for.** Deciding what to record is not
deciding what to do: every operation a command becomes or composes is the diagram's, unchanged, and
the fact that this layer can compose operations or group commands into one step is not a license for
it to change one on the way.

## 4. The session owns the diagram

A session's diagram is held in a field of its own — the one it was created over, written once in
`new` and never again — or in a step of the history, and the only thing that changes it is a command
the session was given. **No method of a session hands out a `&mut Diagram`, and no method of a
session takes a `&mut Session` at all.** Every method is asked over `&self` and hands a new session
back, so there is no borrow a caller could be given that would let it change one in place.

**That is the enforcement, and it is worth being exact about how it works now.** A `&mut Diagram`
anywhere in the surface would be the old thin version of this rule — one field and one absence,
voidable by a method returning a mutable reference, with nothing failing when it was. The absence of
a `&mut self` is not that: a caller cannot reach a session's internals because the type hands out no
route to them, and the one failure this layer exists to make impossible — a session recording
faithfully while a caller changes its diagram behind it — has no spelling left in this crate. **The
price is that a caller has to keep what it is given**: discarding the result of `perform` changes
nothing at all, which is a warning rather than a failure, and a warning the surface cannot make for
a caller who wrote `let _ =`.

**A session is a value in the same way a diagram is, and it is asked the same way.** A diagram hands
back a new diagram from every one of its operations rather than changing the one it was given, and a
session over a diagram does the same. **What it buys is shareable history**: two sessions standing
at different positions in one history hold the same steps and the same diagrams, and a new one costs
a new position and at most a new leaf. What it costs is one node split per operation, which is why
this is written down rather than assumed — the layer has no caller that keeps two sessions yet, and
the first one that does is what settles whether the persistent sequence earns its keep.

**This is a claim about one diagram, not about diagrams.** `monospace-diagram` keeps its whole
public API, and every one of its eight operations stays as usable as it is today by anything that
owns a diagram of its own. The guarantee is that a diagram a session owns is changed through the
session and nowhere else. A caller that wants to edit without a history holds a `Diagram` and edits
it, which is what happens today and is not deprecated by this layer.

## 5. Steps

A step is a diagram as it was left, together with the command that left it. The session pushes one
after it carries out a command, and **the one state no step holds is the diagram the session was
created over**, which is a field of its own and is written once.

**Both halves are needed, and a diagram alone cannot stand in for the other.** A diagram records
what is true, never what was done to it — a figure dragged one cell and the same figure teleported
across the diagram differ as gestures and are identical as states — so whatever eventually tells
those apart has nothing to read in a pair of diagrams. That is what the command beside it is for,
and it is why the command is stored rather than derived.

**A step also records the scope its command touched, as `Affected::One(id)` for a single target or
`Affected::Whole` for a whole-diagram command, and for one command that is not the command's to
say.** Every command that carries an `id` names it there; `Add` carries no identity, because the
diagram assigns one, so `evaluate` hands the identity back beside the diagram and the step records
it. **`Hang` names the connector whose end moved**, not the `target` it hangs from: what the step
changed is the figure a walk over the history has to find. Whole-diagram commands (`Clear` and
`Import`) record `Affected::Whole` when they actually change the diagram — even when only one figure
was removed or retained — and record no step when nothing changes (an already empty diagram or an
empty retained set), which keeps a whole-diagram step distinct from `None` — no step in the
requested direction — on `affected_by_undo` and `affected_by_redo`. **Recorded rather than
derived**, because the one command that cannot name what it made leaves nothing to read it off, and
comparing the two diagrams would not tell a figure moved one cell from the same figure teleported.

**The state a command found is the step before it.** A step therefore says what a command produced
rather than what it started from, and what it started from is one place further back — which is what
makes undo a walk over the sequence rather than a subtraction from it.

**Holding the diagram the session was created over in the field keeps one rule rather than two.**
The diagram in hand is that field or a step, decided by the position alone, and the field is written
once, so what it holds is the same for the whole life of the session. **The other order works too**
and would make the field hold the newest state rather than the first: a second place a diagram can
be, one whose contents change with every command, and an answer at the end of the history that is a
case of its own because the newest state is the one state kept outside it.

**One command that changed the diagram is one step, and the session merges nothing.** A caller asks,
and what it asked for is one thing the caller may give back. The session records and does not
interpret: it holds what the command answered and what the diagram looked like afterwards, and it
draws no conclusion from the pair. §3 says why that conclusion is available and _Deliberately
unresolved_ says what is left to write.

**Evaluation has three typed outcomes.** `Command::evaluate` answers `Applied { diagram, affected }`
when the diagram changed, `Noop` when the command is applicable but leaves the diagram as it found
it, and `Invalid(CommandError)` when a precondition of the diagram it was given fails. **Every
`Noop` records no step and every `Invalid` records no step**: a change that gives back the figure it
found — a box at its smallest shrunk again, a line at its shortest shrunk again, a figure brought
forward or to the front at the front, backward or to the back at the back, a figure set to the
stroke it already has, `MoveEndpoint` on an absolute endpoint with `out` alone, or `Clear` on an
already empty diagram — is `Noop`, and a command naming a figure the diagram does not hold, a figure
of the wrong kind (such as `Resize` on a connector), or an endpoint or target that violates its
precondition is `Invalid` with the matching `CommandError` variant: `ShapeNotFound`,
`IncompatibleShapeKind`, `InvalidTarget`, `EndpointAlreadyAbsolute`, `EndpointIsReference`,
`UnresolvedReference`, `BatchStepFailed`, or `BatchDepthExceeded`. **A step is a change**, and a
step that gives the same diagram back is one `Undo` presses past: a person who presses it once sees
nothing happen.

**What answers it is the command, and not the caller.** The session does not ask what was meant; it
asks the command what it did, and `evaluate` answers with the diagram it leaves, `Noop`, or
`Invalid(error)`. **Why not** recording the step and letting `Undo` skip it: the empty steps stay in
the history, and `can_undo` stops being answerable without walking it. **Why not** comparing the two
diagrams in the session: a diagram holds no equality of its own, and the command already knows
whether it changed anything, what scope it touched, and why it was rejected.

**`Session::try_perform` returns the typed outcome and `Session::perform` delegates to it**, giving
back the new session on `Applied` and the unchanged session on `Noop` or `Invalid`; that keeps the
fluent `session = session.perform(command)` chain for the TUI and CLI. **`Session::preview` runs the
same evaluation over `&Command` and returns `PreviewOutcome`** — the diagram it would leave on
`Applied`, or `Noop` or `Invalid(CommandError)` — without mutating the session, recording history,
or discarding the redo branch, so a client can show what a command would do before committing to it.
`CommandError` implements `Display` and `std::error::Error`, so a caller can surface its message
directly.

**A `Batch` is one step whose outcome is evaluated over the sequence.** It runs each subcommand
against the diagram the previous one left and stops on the first `Invalid`, wrapping it as
`BatchStepFailed { index, error }` with the diagram discarded (atomic rollback). A batch that
applied nothing is `Noop`; one that applied two or more subcommands whose effect cancels out to the
starting diagram — same `shape_count()` and equal `shapes()` in drawing order — is also `Noop`,
without deriving `PartialEq` on `Diagram`. Its `Affected` is `One(id)` only when every applied
subcommand touched that same one figure, and `Whole` otherwise; `Noop` subcommands are ignored when
accumulating it. Nesting is bounded by `MAX_BATCH_DEPTH = 8` with the outermost `Batch` at depth 1,
and a deeper entry returns `Invalid(BatchDepthExceeded)` atomically. **Why not** widen `Affected` to
a list of identities: it stays `Copy` and shared across `perform`, `undo`, and `redo`. **Why not**
treat any batch with an applied step as a change: a cancelling sequence would record a step that
changes nothing.

**A command that changes nothing leaves the history untouched, what was ahead included.** The
position does not move, so a no-op between a give-back and a redo discards no branch. **A branch is
discarded by moving on from a state**, and a command that changed nothing did not move.

## 6. Giving a change back

**Giving a step back restores the state one step further back, whole.** Nothing is computed and
nothing is inverted: the step carries the state, and undo is that state becoming the diagram again.
**At the oldest position what comes back is not a step at all** but the diagram the session was
created over, which is the one state the history does not hold — so the walk has one end that is a
field rather than an entry, and a caller cannot tell the two apart from what it is handed. The
diagram gives back its eight operations for callers that hold one of their own; it is not what a
session undoes, and asking it to would be asking the value to remember. **What comes back is a
session standing one place earlier over the same steps** — a new position rather than a new history,
and no diagram copied to produce it.

**The history is linear.** A session at a position has steps behind it and steps ahead of it, and
giving a step back moves the position rather than removing anything. A command that changed the
diagram, carried out while the position is behind the end, discards the steps ahead, which is what
makes the history a line rather than a tree: there is one way back from any point, and only the
newest one is kept. **A command that changed nothing discards nothing** (§5): it is not a step, so
the steps ahead survive.

**Nothing is given back when there is nothing to give back.** At the oldest position there is no
step behind, and at the newest there is none ahead, and asking in either direction changes nothing —
the same answer the diagram gives a reference to a shape that is not there. Both are answerable
without carrying it out, which is what lets a caller grey out a control rather than guess.

## 7. What a session hands out

Two things, and they are not the same kind of thing.

A **reference to the diagram**, for drawing. Nothing is copied and nothing can be changed through
it, which is what makes it the answer for the caller that repaints on every event.

A **copy of the diagram**, for somebody who will keep it. `Diagram` is `Clone`, so a caller that
wants one takes it, and a method on a session would be a second way to say the same thing. The copy
is a diagram like any other: changeable, free of the session, and unconnected to it. **What "free of
the session" costs to be true of is worth saying now**: the copy shares every figure with the
original rather than duplicating it, which it may do because nothing in a diagram is mutable — the
session still cannot be reached through the copy, and dropping the copy frees nothing the original
holds.

**A copy of the session joins it, and that copy shares its steps as well as its figures.** Two
sessions over one history are two positions rather than two histories, and what a caller keeps a
session for — walking back over it, standing at another place in the same walk — is what the sharing
is for. Nothing in this layer needs two yet, and the property is here because the first caller that
does will not have to ask for it.

**"The diagram" is therefore two things, and a sentence that uses the word is ambiguous until it
says which.** The one a session owns is live and has a history; a copy is a value that does not. The
ambiguity is worth one sentence rather than two names, because both are diagrams in every sense
`monospace-diagram` gives the word.

**Callers recover the identities `Import` assigned from the diagram before and after `perform`.**
Keep the destination's figure count before `perform(Command::Import { diagram })`; the trailing
entries of `shapes()` afterwards give the newly assigned identities in drawing order. To recover the
full old-to-new mapping, pair that tail one-to-one with the retained source identities in parsed
drawing order (after dropping connectors naming figures outside the remaining set).

## 8. Deliberately unresolved

- **When one command is a step rather than several.** §3 settles where the answer lives — the
  command is given the session, so the command is asked — and leaves it unwritten, because no caller
  produces a gesture yet. It would come back when one does, which a drag is.
- **How many steps a session keeps.** Nothing here bounds the history, and a diagram is a value
  rather than a handful of bytes, so an unbounded history is an unbounded amount of memory. What
  would settle it: the first diagram big enough for the copies to be felt rather than measured. A
  bound discards from the far end, which is the only end it can discard from without changing what
  undo means. **What the change that made a session a value did to this figure**: a session no
  longer copies its history, so 1000 steps cost 949 B each rather than 40 122 B, and a 300-shape
  session holds 0.9 MiB rather than 38.3 MiB. **The growth is still linear in the number of
  commands**, which is the whole of why the question is still open here — a bound is still the
  answer to a different question, when a history is too long to be worth keeping at any cost, and
  this section is not where that is decided.
- **Whether a session knows where its diagram came from.** Which file, whether it has unsaved
  changes, whether it has a name at all — none of it is here, and none of it is refused either.
- **How a command is written as text.** A command carrying its own fields is what makes a line of a
  script possible, and nothing here reads or writes one. What would settle it: the first caller that
  wants to replay a list of commands rather than type them.

## 9. Properties worth testing

- Giving back every step in order reaches the diagram the session was created over.
- `Session::try_perform` records a step only on `Applied`; `Noop` and `Invalid` leave the diagram,
  the history and the redo branch untouched, and `Session::perform` ignores both.
- `Session::preview` returns the outcome for `&Command` without mutating the session, recording
  history, or discarding pending redo steps.
- A failing `Batch` rolls back atomically, reports the failing index and inner error, and preserves
  the redo branch; an empty, all-`Noop` or net-zero cancelling `Batch` is `Noop`; a batch nested 8
  levels deep applies and 9 levels deep is `Invalid(BatchDepthExceeded)`.
- A batch's `Affected` is `One(id)` when every applied subcommand touched that same figure and
  `Whole` otherwise.
- Redoing them reaches the diagram the session held before any of it was given back.
- A step records the scope its command touched — `Affected::One(id)` for single-target commands (the
  command's `id`, or for `Add` the identity the diagram assigned) and `Affected::Whole` for
  whole-diagram commands such as `Clear` — and a session answers `Some(scope)` for the step behind
  or ahead, distinct from `None` at either boundary, without walking either.
- A command that is `Noop` — a box at its smallest, a line at its shortest shrunk again, a figure
  brought forward or to the front at the front, backward or to the back at the back, or `Clear` on
  an already empty diagram — leaves the diagram equal, records no step, and leaves what was ahead of
  the position ahead.
- A command that is `Invalid` — a figure the diagram does not hold, a figure of the wrong kind such
  as `Resize` on a connector, or an endpoint or target failing its precondition — leaves the diagram
  equal, records no step, and leaves what was ahead of the position ahead.
- A command that changed the diagram, carried out after a step was given back, leaves nothing ahead
  of the position to give.
- Each command becomes one of the diagram's eight operations or composes them (as `Import` composes
  `add` and `replace`), and no command reaches the diagram by any other way. All eight diagram
  operations are reached by commands (`add`, `clear`, `replace`, `forward`, `backward`, `to_front`,
  `to_back`, and `remove`).
- Drawing what a session holds and drawing the diagram it was created over produce equal buffers
  when no command has been carried out.
- A copy a session handed out does not change when the session's diagram does.

## 10. Open questions

Each of these is waiting for an answer, and the answer is prose in this document, or in the module
that owns what the question is about where nothing outside it can observe the choice. A feature spec
that needs one of them answered amends this document first and then implements the slice.

- **Can a session be handed a diagram that has already been edited?** A diagram is a value, so one
  can be produced any way and opened. Whether the session should care where its diagram came from is
  _Deliberately unresolved_, and this question is what settles it.
