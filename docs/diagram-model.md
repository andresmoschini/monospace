# The diagram model

**Status:** Design intent, not observed behavior. Nothing described here is implemented. It is
written down first so that each feature spec can implement a slice of it and say which slice, rather
than restating the whole model or inventing its own vocabulary. Amend it when reality contradicts
it, and say so in the commit.

**Created:** 2026-09-14

This document describes the layer above [the buffer and render model](model.md): what holds a figure
after it has been drawn. [`model.md`](model.md) owns the buffer, the cell, stamping, glyph sets,
rendering and shapes, and it is deliberately not extended here — the two layers are separate crates
and separate documents for the same reason. The core is the layer that draws and a diagram is the
layer that remembers, and a crate boundary is the only thing that keeps the second from reaching
into the first: a `Diagram` in the core would be its first long-lived mutable value, in a crate
where every other type is constructed, used and dropped, and a crate cannot reach a private item, so
"no more privileged than any other dependent" is the compiler's to enforce rather than a reviewer's.

Where that model's every value is constructed, used and dropped, a diagram is kept. It is the source
of truth, and the buffer becomes what it always was underneath: a working surface rebuilt from the
diagram whenever a picture is wanted. This is the answer to the question `model.md` left open under
_Open questions_ — how mutable state for editing is exposed — and the answer is that it is not
exposed by the core at all.

What this document does not describe: how a diagram is read from a file or written to one, how
positions are computed for a caller who does not want to give them, and anything about an
interactive application. Those are layers above this one, and two of them now have documents of
their own: [`editing-model.md`](editing-model.md) owns what it means to change a diagram, and
[`monospace-description`](../crates/monospace-description) owns the file format — the latter with no
document beside it, because nothing about it is decided here that is not decided by the JSON. This
one stays the diagram itself.

## 1. Vocabulary

| Term        | Meaning                                                                                                                       |
| ----------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `Diagram`   | Shapes in an order, drawable, changeable; the source of truth                                                                 |
| `Shape`     | One figure in a diagram: its kind, its parameters and its position; its identity and its place in the order are the diagram's |
| `ShapeId`   | A shape's identity: an ordinal, unique within its diagram when the diagram issued it                                          |
| `Anchor`    | One of four named points a shape may offer: the center of each of its sides                                                   |
| `Position`  | Either an absolute point or a reference                                                                                       |
| `Reference` | A `ShapeId`, an `Anchor` on it, a horizontal and vertical offset, and an outward gap (`out`)                                  |
| `Delta`     | How far a figure moves along each axis, or how far from it a reference stands: a horizontal and a vertical amount             |
| `Order`     | The sequence the diagram holds its shapes in; its front is drawn first                                                        |
| `Ownership` | What a drawing records at every position: which shape the cell there belongs to                                               |

A diagram's `Shape` and the core's `Shape` share a name and are different things. The core's is a
value that draws and answers nothing about itself; this one is stored, identified, replaced and
reordered, and draws by constructing the core's. The pattern is worth naming: the core answers _what
do I draw_, the diagram answers _what is this and where does it belong_, and a type that tried to
answer both would be answering the second for callers that only asked the first. Where both appear
in one sentence, the core's is named as the core's.

## 2. The diagram

A diagram holds shapes in an order and nothing else. It does not hold a buffer, a window or a
rendered picture. The buffer it writes into is given to it when it draws, and it keeps it no longer
than that drawing; a glyph catalog it is never given at all, because it never renders — see
_Drawing_.

**The figures are held apart from the order that draws them.** A mapping from an identity to a
figure says which figure answers to a name, and a sequence of identities says which of them draws
first; neither says anything the other cannot, and naming a shape almost always means the first
while rendering means the second. **The two are written together and they always agree**: one
identity stands once in the order and names one figure, so a lookup answers and the drawing walks
the order alone.

**A diagram is a value, and changing one produces another rather than editing one.** Every one of
its operations takes the diagram it was given and hands back a diagram, and the one it was given is
unchanged whichever of them a caller keeps: a copy is held, drawn, changed and dropped without the
first knowing it exists. **What a copy shares rather than duplicates is an implementation and
nothing here promises otherwise** — what this section does promise is the other half, which is that
a copy is free of the original either way, and that holds because nothing in a diagram is mutable.

The order is a sequence, and its **front** is the end drawn first. A shape nearer the front decides
a cell before one behind it. Nothing about the order is a coordinate: it says which shape decides
first, and that is all it says.

Two boxes written in this order, where the second is the front and decides the two cells they share
— its own border survives where the first box's does not, and the first box's does not compose with
anything because the second never left those sides open:

<!-- render: 6x4
{
  "next_id": 3,
  "shapes": [
    { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
      "stroke": "light" },
    { "kind": "box", "id": 2, "at": { "x": 2, "y": 1 }, "size": { "width": 4, "height": 3 },
      "stroke": "light" }
  ] }
-->

```text
┌──┐
│ ┌┼─┐
└─┼┘ │
  └──┘
```

<!-- /render -->

Groups of shapes are out of this model. A shape belongs to a diagram directly, and there is no
nesting.

## 3. Identity

Every shape in a diagram has an identity, and it is an ordinal — a number, `1`, `2`, and so on, and
never `0`. A caller may choose the identity a shape is added under, or let the diagram issue one.
The identities **the diagram issues** are unique within that diagram, and an ordinal it issues is
**one no figure is already under**: a diagram that handed out an ordinal a figure already sits under
has not kept its own numbering unique, so the counter steps over what is taken. Uniqueness holds
within the diagram as it stands: `clear` preserves the counter and may reissue an ordinal a cleared
figure held, and the counter stops at `u16::MAX`, where `add` refuses only when every ordinal from
the counter up is occupied.

An identity a caller supplies **names one figure**. A second shape put under an identity the diagram
already holds **replaces** the figure there and leaves its place in the order alone, so the identity
is drawn once. **Refusing it would be the other answer and it is not this one**: nothing in this
model reports anything anywhere, so a refusal is a figure the caller asked for and did not get, with
no way to tell it from a figure that was never added.

**Zero is not an identity**, and that is the one rule the type itself carries rather than this
document. It is a rule about the value rather than about a diagram: nothing here ever issued a `0`,
and a diagram whose first addition is `1` says so. Who issues an identity is a question the rule
above answers and it stays here; whether two figures may share one is settled — they may not, and
that is what the replacement above is.

**The ordinal is a `u16`, so a diagram holds at most 65 535 figures.** The identity is recorded
beside every stamped position, so its width is paid once per cell a drawing decides, and 65 535
figures is past what a diagram anyone edits holds. **What that costs** is a diagram that outgrows
it: the counter stops rather than wrapping to the `0` that is not an identity, and the addition
after the last ordinal is refused.

An identity is what makes a shape findable after it has been placed: it is how a position refers to
another shape, how a change names what it is changing, and what a position on the screen resolves
back to. It survives every change to the shape it names, including replacing it and reordering it —
and, where the identity is the caller's rather than the diagram's, it survives the shape being
**listed** somewhere else, because an identity does not move when the order it is written in does.

Editing an identity after the fact is an open question below. Handing one to the diagram is a
different matter and is settled: `ShapeId::new` builds an identity from its ordinal, and a change
that puts a shape under one puts it there under that ordinal. **The type itself is the core's** — it
is what a stamp records, and the core cannot hold what only this layer names — while the rules above
stay here, because which identities a diagram issues is not a question the core has.

## 4. Positions

A shape's position is either **absolute** — a point, in the same coordinates the buffer uses — or a
**reference**: the identity of another shape, an anchor point on it, and a horizontal and a vertical
offset. A reference is resolved by asking the referenced shape for that anchor and adding the
offsets, so it is derived from where that shape is now rather than from where it was when the
reference was made. Moving the referenced shape moves everything that hangs from it, which is the
whole point of having references at all.

**The gap from that side may also be written in the side's own words.** An `out` of one cell is one
cell away from the shape, whichever of the four sides names it — `(0, -1)` out of a `top`, `(+1, 0)`
out of a `right`, `(0, +1)` out of a `bottom` and `(-1, 0)` out of a `left`, which is the one axis
the side does not run in. It is **added to** the offset rather than put in its place, so a figure
may write either one or both, and one that writes neither is a reference standing on the border. It
is signed, so a negative `out` is a point inside the shape; like every other amount in the format it
is not checked against the side or clamped, so an `out` and an offset pushing one axis in opposite
directions add and may cancel, and nothing reports it. **A reference stores both `offset` and `out`
separately and sums them when resolving**, so both amounts can be inspected, serialized and edited
independently. **A displacement reaches neither amount**: it moves a fixed point and leaves a
reference exactly as it stands, so a reference's gap belongs to whoever placed it rather than to the
figure that happens to be moving. The amount _along_ the side gets no second spelling, because it is
the other of the two amounts the offset already carries, and one pair of screen amounts is one gap.

**Only a connector's endpoint holds a reference, for now.** Every other shape's position is
absolute, and _Attachment_ below is where the reference lives. A reference therefore names a box or
a line, both positioned absolutely, or a connector, which answers no anchor point: the chain is one
link long, nothing resolves through anything else, and no cycle can be built. That is a restriction
of scope rather than a second rule about resolution, and what it buys is the third way of failing
removed rather than handled. Issue #89 widens a reference to any shape's position, and the cycle
question belongs to it. Whichever of the two doors opens first — that issue, or a connector that
answers anchor points — is the slice that has to make resolution cycle-safe and say what a cycle
resolves to, and it inherits the intended answer rather than a blank page: nothing, like any other
reference that does not resolve.

Displacing a figure moves every position it holds, and a fixed point moves by the delta. A reference
has no coordinates to add to and is left exactly as it stands, so displacing a connector whose
endpoint hangs from a box moves the connector's fixed end and leaves the attachment alone — a
half-attached connector stretches rather than sliding. That is what makes a displacement a property
of one figure rather than of a diagram. The other direction still holds, because resolution is
dynamic: moving the box carries the endpoint with it.

**Taking a shape out freezes what hung from it.** Every reference **naming the removed shape**
becomes the absolute point it was resolving to at that moment, so what hung from it stays drawn
exactly where it stood rather than being re-routed, dropped or repaired. A reference naming
**another** shape is left exactly as it was, and so is one naming an identity the diagram does not
hold: the removal did not create that broken reference and does not repair it. Only the figures that
name the removed shape are rewritten, and only in the position that named it — which leaves every
other figure byte for byte as a claim about a whole diagram rather than about the figure that moved,
and no single arrangement establishes it for all of them. A frozen end is an ordinary absolute
position, with no second kind of point and no name for it. The loop behind the rule is not visible
from here and does not belong here.

Nothing is the answer in two cases, and the model treats them as one:

| The reference names                        | Resolves to |
| ------------------------------------------ | ----------- |
| a shape the diagram does not hold          | nothing     |
| an anchor point that shape does not answer | nothing     |

A shape whose position does not resolve is **not drawn**. It writes nothing, owns no position, and
answers no anchor point of its own, so a reference to it resolves to nothing in turn. There is no
error and no report: an unresolved reference is a normal state of a diagram being built, not a
fault. This is _Degenerate arrangements_ from [`model.md`](model.md) applied one layer up. A way to
ask which shapes a diagram could not draw is issue #88.

## 5. Anchor points

A shape may offer four named points: the center of its top side, of its right side, of its bottom
side and of its left side.

An anchor point is an absolute position, computed from the shape's own position when it is asked
for. **A shape answers each of them itself, and may answer none**: the four are what can be asked,
not what must exist. Deriving all nine from one bounding rectangle was declined because a rectangle
is a poor description of some figures — the center of an L-shaped connector's rectangle is off the
connector, and a center that is not on the figure is worse than no center at all, since it resolves
and puts a box somewhere nobody pointed. Answering nothing is an ordinary answer, and it is what
lets a figure with no honest answer wait for a slice of its own rather than be given a fictional
one.

A **box** answers all four, from its position and its size.

A **line** answers as a flat box: it has no thickness, so on a horizontal line the top center and
the bottom center are one point, its middle, while the left center is its left end and the right
center its right end. A vertical line is the same seen sideways.

An **connector** answers nothing for now. A route with bends has no honest answer to most of these,
and none of them is needed to draw one.

Four, rather than the nine issue #62 lists. What the corners and the center are waiting for is a
consumer, and issue #90 is where they arrive: an anchor exists to hang a connector's endpoint from,
and a side is the only one of the nine an endpoint has an unambiguous relationship with. It is also
what keeps the question in _Attachment_ answerable, since a side has an outside and a corner does
not.

**The anchor queries are public.** `Shape::anchor` answers the cell of one side or `None` when the
kind answers no anchor, and `Shape::anchors` answers the four side centers in canonical order
`[Top, Right, Bottom, Left]` as `ResolvedAnchor` values pairing each cell with the leaving direction
of its own side; a connector answers `None` to both. `Endpoint::resolve_geometry` resolves one
endpoint to a `ResolvedEndpoint` whose `terminal_cell` includes the reference's `offset` and
`effective_out` while `anchor_cell` is the base anchor cell on the target figure, or `None` for an
absolute endpoint; a reference that does not resolve answers `None`. `Diagram::geometry` returns a
`ShapeGeometry` for every figure in drawing order back to front, the same order `shapes` yields,
with a box's or line's `size` equal to the extent its anchors are measured on and a connector's
unresolved endpoints as `None` rather than an error.

## 6. Attachment

A connector's endpoint is a position, the direction the connector leaves it in, and a terminal —
that is `model.md`'s definition. What this layer adds is that the position may be a reference, and
an endpoint is the only position in this model that may be one. An endpoint attached to a shape
moves when that shape moves, and a connector with an endpoint whose reference does not resolve is
not drawn, by the rule in _Positions_: it is a shape whose position does not resolve. A connector
with two attached endpoints is the figure this model exists to make possible.

A **frozen** endpoint is attached to **nothing**: it is an absolute point like any other, so there
is no side for it to name and no figure to name one against. That is the whole of what a removal
does to an attachment, and _Positions_ is where the rule it follows is stated. It freezes at the
effective position it was resolving to, so taking a shape away preserves the connector's visual
placement without jumping onto where the border stood.

The direction an attached endpoint leaves in is derived from the anchor it attaches to: outward from
that side (`Top` leaves `Up`, `Right` leaves `Right`, `Bottom` leaves `Down`, and `Left` leaves
`Left`). An absolute endpoint carries its own leaving direction, and an attached endpoint that
freezes when its target figure is removed preserves the leaving direction of the anchor it was
attached to. The terminal it carries remains the caller's, while what a symbol terminal writes
follows from `leaving`.

**Non-arm terminals attached to a side stand one cell outward by default.** An `Arm` terminal joins
and composes with the border cell (`effective_out = reference.out + 0`), turning the border cell
into a junction (`├`, `┤`, `┬`, `┴`). A non-arm terminal (`Symbol` or `Glyph`) does not compose: it
overwrites the cell it lands on. Attached non-arm terminals therefore resolve with an automatic `+1`
outward cell offset along the anchor's normal (`effective_out = reference.out + 1`), so an arrow
terminates against the target shape's boundary from the outside without overwriting the border line.

**An explicit `out` is additive to the base offset.** An explicit `out: 0` (or omitted) yields
`effective_out = 1` for symbols, while `out: 1` yields `effective_out = 2` (a two-cell gap), and
`out: -1` yields `effective_out = 0` (intentionally placing the symbol on the border cell). The rule
is symmetric across both `from` and `to` endpoints.

A connector's `from` endpoint standing on the right border of a box, and its `to` endpoint out in
the open. The cell at `(3, 1)` reads `├`, and neither figure wrote a junction there — the box's
border and the connector's arm terminal composed into one, which is the whole point of a side being
an anchor rather than a corner:

<!-- render: 8x3
{
  "next_id": 3,
  "shapes": [
    { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
      "stroke": "light" },
    { "kind": "connector", "id": 2,
      "from": { "at": { "kind": "point", "x": 3, "y": 1 }, "leaving": "right",
                "terminal": { "kind": "arm" } },
      "to":   { "at": { "kind": "point", "x": 7, "y": 1 }, "leaving": "left",
                "terminal": { "kind": "arm" } },
      "stroke": "light" }
  ] }
-->

```text
┌──┐
│  ├────
└──┘
```

<!-- /render -->

An arrow terminal attached to the left side of a box with default `out: 0` stands at `x = 6` without
touching or overwriting the box border at `x = 7`:

<!-- render: 11x3
{
  "next_id": 3,
  "shapes": [
    { "kind": "connector", "id": 1,
      "from": { "at": { "kind": "point", "x": 0, "y": 1 }, "leaving": "right",
                "terminal": { "kind": "arm" } },
      "to":   { "at": { "kind": "reference", "shape": 2, "anchor": "left" },
                "terminal": { "kind": "symbol", "style": "solid" } },
      "stroke": "light" },
    { "kind": "box", "id": 2, "at": { "x": 7, "y": 0 }, "size": { "width": 4, "height": 3 },
      "stroke": "light" }
  ] }
-->

```text
       ┌──┐
──────▶│  │
       └──┘
```

<!-- /render -->

## 7. Drawing

A diagram draws into a buffer the caller gives it, and that buffer's origin and size are the window.
It writes cells and stops there: turning them into text is the caller's, with the glyph catalog the
caller holds. The diagram measures nothing of its shapes and sizes nothing: a shape may answer no
anchor point at all, so there is nothing to measure a canvas from, and what falls outside the window
is clipped exactly as a stamp outside a buffer's window has always been. Which part of a diagram to
draw is the caller's question in any case — a terminal draws what fits at the scroll position it is
at — so the window being the caller's does not depend on the diagram's inability to measure itself.

**A sink at the boundary can measure the traffic, and the window does not decide that answer.**
`FootprintSink` accumulates every stamp's position before the buffer decides whether it holds the
position, so a figure the window clips, one another figure covers, and one whose cell decides no
side all count. The answer is the `Footprint` of _The buffer_ in [`model.md`](model.md) — how far
the drawing reaches, not which part of it to show, which stays the caller's question.

Shapes are visited from the front of the order to the back, and every cell is stamped with `Below`.
By _The two orders are equivalent_ in [`model.md`](model.md), that produces the same buffer as
visiting them back to front with `Above`, so nothing about the picture depends on the choice.

**The order is composition, not occlusion.** A shape in front does not hide what is behind it; it
decides first. Its base stroke wins, its arms win on the sides it decided, and the sides it left
`Unset` fall through — which is how two crossing lines produce a junction rather than one
interrupting the other. A figure that does hide what it covers does so by writing literal glyphs,
which is what a box's fill and its text already are. That is the whole of the opacity this phase
has.

**A figure may be composed of more than one core figure, and the later stamp decides where they
meet.** The diagram's box is the first: it stamps its `BoxShape` and then, when it holds a text, a
`TextShape` over the interior, so a labelled filled box reads its text over its fill and a line
reaching the border keeps its junction unless the text covers that cell. **The once-per-position
property is the core figure's rather than the composition's**: a position the text covers is written
twice across the two figures, deliberately, and each figure alone still writes nothing twice. Text
is not an identity of its own either — the box carries it, moves it with its own position, and
answers the same four anchors with it as without it.

Neither line knows the other is there, and neither one is in front in any way that matters — the
front-most one is the horizontal, and the cell where they cross is `┼` rather than a `│` with a gap
in it:

<!-- render: 7x5
{
  "next_id": 3,
  "shapes": [
    { "kind": "line", "id": 1, "at": { "x": 3, "y": 0 }, "len": 5, "orientation": "vertical",
      "stroke": "light" },
    { "kind": "line", "id": 2, "at": { "x": 0, "y": 2 }, "len": 7, "orientation": "horizontal",
      "stroke": "light" }
  ] }
-->

```text
   │
   │
───┼───
   │
   │
```

<!-- /render -->

Drawing is repeatable and changes nothing about the diagram. Drawing the same diagram twice into two
equal windows produces two equal buffers.

## 8. Ownership

Drawing records, at every position, which shape the cell there belongs to. The record lives in the
buffer, beside its cells rather than inside one, so a drawn diagram is one thing rather than two,
asking what is at a position is asking the buffer, and two cells that look the same are the same
cell whoever wrote them. **What the buffer keeps is the `ShapeId` itself**, which the core now holds
for exactly this reason, and it is asked for with a position **counted from the window's own
corner** — the column and row a click arrives as, rather than a point in the plane — so a caller
that draws a rectangle asks about that rectangle without reading the window's origin first. The
buffer is the only place that could hold the record at all: a shape writes through a surface with no
reader, so anything watching from outside sees stamps go past without learning what they did, and
telling a stamp that decided something from one that changed nothing is not available to a writer
that cannot read.

The identity rides on the layer a figure draws through rather than on the write itself, so a figure
is never told which identity it draws under and a figure with an identity parameter — one that could
be drawn under two, or under none — is not something this model has. A figure drawn by nobody owns
nothing, which is what a shape the core draws on its own gallery gets.

**A cell belongs to the front-most shape that decided it.** A shape that stamps a position and
changes nothing there takes nothing, because ownership is about what is on the screen rather than
about who passed by. A position nothing decided — one no shape wrote, or one whose every arm is
still `Unset` — belongs to nobody, and so does every position outside the window that was drawn
into.

A cell is owned whole. Where the front-most shape left a side `Unset` and a shape behind it decided
that arm, the glyph is made by both and the cell belongs to the front one. The rest is not recorded
yet: when an editor needs it, what it gets is a list of owners for the position, front-most first,
because a character is what a person clicks on and the arms inside one cannot be pointed at
separately.

**A position nobody owns was still reached.** The `Footprint` of _The buffer_ in
[`model.md`](model.md) counts every stamp, so a position another figure decided, one whose arms are
all `Unset`, and one outside the window all widen it. The record says what a click lands on; the
footprint says how far the drawing goes. The two are different questions about the same cell, and
neither answers the other.

The record belongs to the drawing that produced it. Changing the diagram does not update it; drawing
again produces a new one.

## 9. Changing a diagram

Eight changes, each naming a shape by its identity except `add` and `clear`. **Each is a function
that takes a diagram and produces a diagram**: none of them changes the one it was given, so a
caller that drops what it was handed has changed nothing at all, and the diagram a caller holds
across two changes is the one the second was given.

| Change   | What it does                                                                               |
| -------- | ------------------------------------------------------------------------------------------ |
| add      | Puts a shape at the front of the order and gives it an identity no figure is already under |
| clear    | Empties the shapes and the order, preserving the counter                                   |
| remove   | Takes a shape out of the diagram, and its identity out of the order                        |
| replace  | Puts a different shape under an identity, in the same place in the order                   |
| forward  | Moves a shape one place toward the front of the order                                      |
| backward | Moves a shape one place toward the back of the order                                       |
| to_front | Moves a shape to the front of the order                                                    |
| to_back  | Moves a shape to the back of the order                                                     |

None of them can fail. Naming a shape the diagram does not hold changes nothing, which is the same
answer _Positions_ gives a reference to a shape that is not there.

**Two questions about the order are reads rather than changes.** `place_of` answers the place a
shape stands in, counting from zero at the back, or `None` when the diagram holds no such shape;
`shape_count` answers how many figures the order holds. The status row is what asks them: the
position a figure stands at is `place_of(id) + 1` of `shape_count()`, and a figure the diagram does
not hold is the same `None` every other operation gives it.

**`add` hands back the diagram and then the identity it gave the shape, in that order.** The caller
needs the name, and deriving it from the counter would publish a number this model keeps to itself;
looking it up afterwards would be asking a question the diagram has just answered by construction.

**The identity `add` gives is one no figure currently stands under**, with **the counter stepping
over what is already taken** rather than naming two figures alike — see _Identity_. Uniqueness holds
within the diagram as it stands: `clear` empties the shapes and the order while keeping the counter
where it was, so an `add` afterwards issues that counter (even if a cleared figure previously held
it), and the counter saturates at `u16::MAX`, where `add` refuses only when every ordinal from the
counter up is occupied. A caller who wants a name of their own puts a shape under one instead, and
that is a different change: it hands back only the diagram, and it does not move the counter, so
what it is called and what the diagram issues next are two separate questions.

**`clear` empties the shapes and the order and leaves the counter untouched.** Unlike looping
`remove`, it freezes no references because no figures remain; clearing an already empty diagram
hands back an empty diagram with the same counter, and the input diagram is unchanged.

**A shape is a value, and changing one is replacing it.** Shapes are immutable. A diagram does not
reach into a box and widen it; it takes a box that is wider and puts it where the old one was. What
survives a replacement is what the diagram owns — the identity and the place in the order — and
everything the shape owns is the new shape's: its kind, its parameters and its position.

Moving is a replacement like any other: the new shape is the old one displaced by a delta. A box and
a line are displaced through their own position, and a connector through its **fixed** endpoints
only: a displacement moves every `EndpointAt::Absolute` and leaves every attached endpoint exactly
where it hangs, so a half-attached connector stretches rather than sliding and one attached at both
ends comes back equal. Displacing a figure builds a value and changes nothing in a diagram;
replacing is what puts the value in. What a displacement means for a position that is a reference is
stated under _Positions_.

Resizing is a replacement too: the new shape is the old one resized by a delta in width and height.
Resizing a box changes its `size` while keeping its anchor `at`, clamped so that neither dimension
falls below 2 (or below its current dimension if it was already smaller) nor exceeds `u16::MAX`. A
line changes its `len` along its orientation (`dx` for a horizontal line, `dy` for a vertical one),
keeping `at`, `orientation` and `stroke`; the length is clamped so it never falls below 1 (or below
its current length when it is already 0) and never exceeds `u16::MAX`; a delta across the
orientation changes nothing. A connector still comes back unchanged. Resizing builds a value and
changes nothing in a diagram; replacing is what puts the value in.

Rotating a line is a replacement too: `with_rotated_orientation` produces a new line with its
`orientation` toggled between `Orientation::Horizontal` and `Orientation::Vertical`, keeping origin
`at`, length `len`, and `stroke` unchanged. Only a line has an orientation; a box and a connector
come back unchanged. Pivoting around `at` is an involution
(`shape.with_rotated_orientation().with_rotated_orientation() == shape`) for every length.
Connectors referencing the line dynamically resolve their anchor coordinates against the new
geometry. Rotating builds a value and changes nothing in a diagram; replacing is what puts the value
in.

Re-stroking is a replacement too: the new shape is the old one with another stroke. Setting the
stroke of a box, a line, or a connector replaces its `stroke` while keeping every other parameter
unchanged. Re-stroking builds a value and changes nothing in a diagram; replacing is what puts the
value in.

Setting a box's text is a replacement too: the new shape is the old one with another text block, or
with none. Only a box holds a text; a line and a connector come back unchanged. Giving a box the
text it already holds is no change, exactly as giving it the stroke it already carries is: a
mutation builds an equal value, and the editing layer records a step only when the value differs.

Inverting a connector's terminals is a replacement too: the new shape is the old one with
`from.terminal` and `to.terminal` swapped. Only a connector holds terminals; a box and a line come
back unchanged. Swapping leaves `from.at` and `to.at` unchanged, preserving anchor references,
offsets, outward clearance, and absolute positions. Giving a connector whose endpoints already share
identical terminals an inversion is an equal value, and the editing layer records no step.

Moving a connector's endpoint is a replacement too: `with_endpoint_moved` produces a new connector
with the targeted endpoint (`End::From` or `End::To`) moved by a delta and adjusted outward by
standoff `out`. Only a connector has endpoints; a box and a line come back unchanged. When the
targeted endpoint is absolute, its point `at` is displaced by the delta, ignoring `out` and
preserving leaving direction and terminal. When the targeted endpoint is attached to another shape,
its `offset` is grown by the delta on both axes and its standoff `out` is adjusted using saturating
arithmetic, without needing target lookups or face-span clamping.

Resetting a connector's endpoint is a replacement too: `with_endpoint_reset` produces a new
connector with `offset` reset to `Delta::ZERO` and `out` reset to `0` on the targeted endpoint
(`End::From` or `End::To`), leaving the other endpoint and all other parameters untouched. Only a
connector with an attached endpoint is changed; a connector with an absolute endpoint and
non-connector figures come back unchanged. Resetting an endpoint whose offset and out are already
zero produces an equal shape value.

Setting a connector's endpoint terminal is a replacement too: `with_endpoint_terminal` produces a
new connector with the targeted endpoint (`End::From` or `End::To`) holding `terminal`, leaving the
endpoint's position, anchor reference, offset, and relative standoff `out` untouched. Only a
connector has endpoints; a box and a line come back unchanged. Setting an endpoint to the terminal
it already carries produces an equal shape value. Because `effective_out` (§6) adds 1 cell of
clearance for non-arm terminals (`Symbol` or `Glyph`) and 0 cells for `Terminal::Arm`, switching
between `Arm` and a symbol or glyph terminal automatically adjusts the rendered standoff cell
without modifying the stored `out` value.

Detaching a connector's endpoint is a replacement too: `with_endpoint_detached` produces a new
connector with the targeted endpoint (`End::From` or `End::To`) frozen at its current resolved
canvas position and anchor departure direction (`reference.anchor.leaving()`), leaving its terminal
style and the other endpoint untouched. When the targeted endpoint is already an
`EndpointAt::Absolute`, or its reference does not resolve in `diagram`, or the figure is not a
connector, the shape is returned unchanged. Because detaching freezes the position resolved via
`Endpoint::resolve` (which accounts for `effective_out`), the visual placement of the terminal cell
is preserved exactly without jumping.

Setting a detached endpoint's leaving direction is a replacement too: `with_endpoint_leaving`
produces a new connector with the targeted endpoint (`End::From` or `End::To`) holding `leaving`,
leaving its canvas position, terminal style, and the other endpoint untouched. Only a connector with
a detached targeted endpoint is changed; a connector with an attached endpoint and non-connector
figures come back unchanged. Setting an endpoint to the leaving direction it already carries
produces an equal shape value.

Attaching a connector's endpoint is a replacement too: `with_endpoint_attached` produces a new
connector with the targeted endpoint (`End::From` or `End::To`) attached to `target` at `anchor`,
leaving its terminal style and the other endpoint untouched. A detached or already-attached endpoint
becomes a reference to `target` at `anchor` with the reference's `offset` and standoff `out`, so
re-attaching an attached endpoint replaces its target, anchor, offset and standoff in one change;
the target must be a `Box` or `Line` that answers `anchor`. The departure direction is derived from
`anchor.leaving()`. Attaching to the reference the endpoint already holds produces an equal shape;
when the target is absent or does not answer the anchor, or the figure is not a connector, the shape
comes back unchanged.

Setting a connector's endpoint to a point is a replacement too: `with_endpoint_point` produces a new
connector with the targeted endpoint (`End::From` or `End::To`) standing at the absolute point `at`
with the given `leaving`, or with the direction it already leaves in when `leaving` is `None` —
derived from its anchor for an attached endpoint without asking the diagram, so a reference the
diagram cannot resolve is rescued as well. An attached endpoint becomes an absolute one even when
`at` is the cell it resolved to, because a reference and a point are different positions. The
terminal style and the other endpoint are preserved, and a box or line comes back unchanged.

Renaming references on a figure is a replacement too: `with_renamed_references` takes a slice of
`(old, new)` identity pairs and produces a copy whose connector reference endpoints are renamed
simultaneously. Each original endpoint identity is looked up once, using the first matching pair,
and the replacement is never looked up again. References naming an unlisted identity, absolute
endpoints, anchors, `offset`, `out`, terminals, and every other field are preserved; boxes and lines
come back unchanged.

Together, `Shape::displaced_by`, `Shape::resized_by`, `Shape::with_rotated_orientation`,
`Shape::with_stroke`, `Shape::with_text`, `Shape::with_inverted_terminals`,
`Shape::with_endpoint_moved`, `Shape::with_endpoint_reset`, `Shape::with_endpoint_terminal`,
`Shape::with_endpoint_detached`, `Shape::with_endpoint_leaving`, `Shape::with_endpoint_attached`,
`Shape::with_endpoint_point`, and `Shape::with_renamed_references` are the fourteen figure
mutations: each produces a new shape value, so looking up a figure and replacing it with the
modified copy is the complete operation.

Removing a shape freezes what hung from it, which _Positions_ states: every reference naming it
becomes the absolute point it was resolving to, and nothing else about the diagram is rewritten. A
shape put back under the removed identity is not re-hung from, because nothing went looking for the
reference the frozen end was.

The four moves do nothing at the end they are already at: `forward` and `to_front` at the front,
`backward` and `to_back` at the back. `to_front` and `to_back` are one change each, not a walk: the
figure leaves the place it stood and is put at one end, so a caller that wants it at the front does
not loop `forward` and record a step per place crossed.

## 10. Properties worth testing

- Drawing the same diagram twice into equal windows produces equal buffers.
- Drawing a diagram front to back with `Below` produces the same buffer as stamping the same shapes
  back to front with `Above`.
- Replacing a shape with one positioned elsewhere and drawing again moves everything attached to it
  by the same amount.
- A reference to an absent shape and a reference to an anchor that is not answered produce the same
  thing: the shape that held the reference is absent from the output and the rest of the diagram is
  unchanged.
- A shape's identity survives a replacement and a reorder.
- Clearing a diagram empties its shapes and order, leaves the input diagram unchanged, and preserves
  `next_id`, so the next `add` issues that counter even if a caller-supplied figure held it before
  the clear — and clearing at `u16::MAX` frees `u16::MAX` for one `add` before a second `add` while
  it is occupied refuses.
- Taking a figure out leaves every figure that referenced it drawn exactly where it was, and the
  rest of the diagram unchanged.
- In an overlap, every position resolves to the front-most shape that decided it, and changing the
  order changes the answer.
- A shape that stamps a position without changing anything there does not take it.
- A position no shape decided resolves to nothing, and so does one outside the window.
- A position resolves to the same shape whether the diagram is drawn front to back or back to front.
  **This is the property the viewport sentence of _Ownership_ is for**, because a caller rendering a
  rectangle other than the window asks with offsets relative to that rectangle and gets a truthful
  answer about a different cell: the offsets are the rectangle's, and no answer tells them
  otherwise.

## 11. Open questions

Each of these is waiting for an answer, and the answer is prose in this document, or in the module
that owns what the question is about where nothing outside it can observe the choice. A feature spec
that needs one of them answered amends this document first and then implements the slice.

- **Can a caller edit an identity after the fact?** Choosing one at the moment a shape is added is
  settled — see _Identity_ and _Changing a diagram_ — and issue #62 anticipated editing without
  asking for it. What would settle it: the first slice that edits rather than writes, which no
  caller has asked for yet.
- **What does a connector anchor to?** Connectors answer no anchor point, so nothing can hang off
  one. What would settle it: a figure that has to attach to a connector, most likely a label on it.
  Answering this is also one of the two ways a chain of references becomes longer than one link,
  which is what brings the cycle question back — see _Positions_.
- **Does moving a set of figures keep their gaps?** The two directions of a single displacement are
  settled and they are **not** the same rule: displacing the figure a reference hangs from carries
  the endpoint with it and leaves the gap, while displacing the figure that holds the reference
  moves its fixed points and leaves the reference standing where it stands — see _Positions_. What
  is not settled is what a caller gets who moves several figures in a row, since each displacement
  belongs to one figure and the two compose into an arrangement nobody chose. Nothing displaces more
  than one figure today: there is no selection, no group and no consumer that moves a set. The
  arrangement two displacements compose into is already pinned, derived from the rule rather than
  decided by it, so a slice that decides it otherwise has to say so rather than discover it in a
  picture:
  [`displacing_the_box_and_then_the_connector`](../crates/monospace-diagram/src/diagram.rs). What
  would settle it: the first consumer that displaces more than one figure at a time, which is a
  selection.
- **What does a group of shapes do to this model?** Issue #58 asks for one, and groups are
  deliberately out of scope here. A group contains shapes, which is the first thing in this document
  that would want to speak about shapes generically rather than by kind.
- **Is a diagram serializable, and in what?** Settled: in JSON, by
  [`monospace-description`](../crates/monospace-description), which is a layer above this one and
  holds no domain logic — it reads a file into a `Diagram`, writes a `Diagram` back to JSON via
  `monospace_description::serialize`, and knows nothing of this crate's operations. The format is
  **no longer provisional**, which is what the application saving a diagram settles: a format nobody
  has to write has no obligations, and one somebody's files depend on does. `Diagram` exposes its
  shapes in drawing order (`shapes(&self)`) and the next identity (`next_id(&self)`) so the
  serializer can reconstruct the wire description without exposing private diagram storage. See
  [the crate](../crates/monospace-description/src/lib.rs).
