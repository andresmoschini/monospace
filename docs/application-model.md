# The application model

<!-- cspell:ignore SmSol SmOut -->

**Status:** Design intent, and what §1 through §5 describe is implemented. It is
[`monospace`](../crates/monospace), built against
[#174](../specs/174-a-full-screen-application-whose-menu-hol.md),
[#175](../specs/175-draw-the-demo-description-or-one-given-b.md),
[#176](../specs/176-scroll-bounded-by-what-the-diagram-occup.md),
[#177](../specs/177-select-a-shape-with-a-click-and-say-in-a.md),
[#178](../specs/178-delete-the-selected-shape-with-the-delet.md),
[#179](../specs/179-move-the-selected-shape-with-the-arrow-k.md),
[#181](../specs/181-undo-and-redo.md),
[#189](../specs/189-the-chrome-is-a-real-interface-the-pop-u.md),
[#238](../specs/238-show-the-origin-and-size-of-the-diagram.md),
[#279](../specs/279-replace-the-status-line-with-the-context.md) and
[#292](../specs/292-select-the-stroke-of-the-selected-figure.md) — every specification that names
this document in its _Model slice_, and the one that created it. §6 _Deliberately unresolved_ and §8
_Open questions_ are what a later change answers. Amend this document when reality contradicts it,
and say so in the commit.

**Created:** 2026-10-20

This document describes the layer above [the editing model](editing-model.md): what is above a
session — the screen's regions, the chrome around them, the state they hold, and what an event
becomes before it reaches any of it. [`editing-model.md`](editing-model.md) owns what it means to
change a diagram and what holds one while it is changed, and this document restates none of it: the
two are separate documents for the same reason they are separate crates, and a rule that lives in
one of them does not live in the other.

What this document does not describe: the controls of the chrome, their states, the focus, the
colors, the geometry of a pop-up, or the commands a person gives the application. Those are
[#189](https://github.com/andresmoschini/monospace/issues/189)'s, and this document names them where
they are decided rather than repeating them.

## 1. Vocabulary

| Term                | Meaning                                                                                    |
| ------------------- | ------------------------------------------------------------------------------------------ |
| `Event`             | What the application is told: the terminal's, or the framework's own                       |
| `Reply`             | What a handler says about an event: ignored, consumed, a frame owed, an action, or an exit |
| `Action`            | What the application does about an event                                                   |
| `Frame`             | One picture of the whole screen                                                            |
| `Region`            | One of the three parts of the screen                                                       |
| `Bar`               | The region across the top, which holds the menus                                           |
| `Status bar`        | The region along the bottom, which shows current status and available commands             |
| `Chrome`            | Everything on the screen that is not the diagram                                           |
| `Shortcut`          | A key the application answers to, and how far it reaches before the chrome is asked        |
| `Configuration`     | What the application is configured with, read once at startup                              |
| `Session`           | The diagram being edited — [the editing model](editing-model.md) owns it                   |
| `Selection`         | The set of figures the drawing inverts: zero, one, or several members                      |
| `Member`            | One figure of a selection; the set holds identities in drawing order                       |
| `Multi-selection`   | A selection holding more than one member                                                   |
| `Sub-mode`          | An ephemeral modal interaction of the diagram region for focused attribute editing         |
| `Global action`     | An action of the process lifecycle, session, history, or chrome, valid regardless of mode  |
| `Contextual action` | An action belonging to the selected shape or active sub-mode, governed by representation   |

**An event is not an action, and the two are kept apart.** The framework hands the application
events — a key, a click, a resize — and a handler answers each with a reply that may carry an
action. A rule that said "a key changes the state" would be a rule about events, and a rule that
said "the session changes" would be a rule about actions, and the difference between them is the
whole of §4.

## 2. The frame

**The screen is in three regions: the bar across the top, the region the diagram goes into, and the
status bar along the bottom.** The bar takes 1 row across the top, the status bar takes 2 rows along
the bottom (the top row for diagram or shape status, the bottom row for contextual commands),
whatever the size of the screen; the region between them takes the rest of it, and a screen too
short to hold the three of them gives the region what is left over. The bar offers the menus —
`File` (holding `New`, `New from AI`, `Open`, `Save`, `Export as Text`, `Open Demo`, and `Quit`),
`Edit` (holding `Undo`, `Redo`, `Copy as Markdown`, and `Modify with AI`), `View` (holding
`Center View`, `Pan Up`, `Pan Down`, `Pan Left`, and `Pan Right`), and `Help` (holding `About`).
`Delete` is not a menu entry: it is a contextual action of the selected figure on the canvas and is
offered in the status bar's command row rather than in the global menu.

**Every cell of the screen is painted on every frame.** The terminal diffs against the previous
frame rather than clearing, so a cell that is not painted keeps whatever was last in it. The frame
therefore paints the whole of the screen it is given — a region that the frame is not using, because
the screen is too short to hold it, is cleared rather than left alone — and what a previous frame
left in a cell is gone with the frame that follows it.

**The order the screen is painted in is part of the picture.** The bar, then the region, then the
status bar, then the drop-down, and the overlay last of all: a widget drawn later covers the one
before it, and a drop-down drawn under the region could not be seen, let alone clicked. **The
overlay layer at the end of the draw order holds the save dialog, the open dialog, the export
dialog, the message dialog, the text editor, the custom terminal glyph dialog, and the AI prompt
modal** (at most one is up at a time), so it covers the drop-down as well, and it sets the
terminal's screen cursor when an open, save, export, or custom glyph dialog's text field or the text
editor's or idle AI prompt modal's buffer holds the focus. A drop-down or a dialog that closes
therefore leaves the region exactly as it was, byte for byte.

**The region's interior is the diagram's window.** The frame is the region's, and the diagram is
drawn inside it: the window is the interior, one cell in from each side, and a click's column and
row are counted from that interior's corner. On launch without arguments the application starts with
a blank diagram, showing an empty canvas. On every frame the application draws the session's diagram
into a buffer the size of the window at the scroll origin, and copies the cells the drawing holds
into the frame one at a time. A cell no shape wrote, and a cell whose glyph the catalog does not
answer, keeps the space the frame's clear painted; the copy writes only what it has.
**`monospace_core::render` is not the way**: the string it returns is the picture and nothing else,
and the buffer behind it is what answers a click.

**The window is the interior at the scroll origin, and the bars are the region's border.** The
origin is the position in the plane the interior's top-left corner reaches, so the view moves and
the region does not: the interior keeps every cell it had, and the bound the content is held to does
not move when a bar appears. An axis whose content does not fit gains a bar drawn over the block's
own column or row, between the four corners — which stay the block's, so a scrolled drawing's border
reads as a border drawn twice — and an axis whose content fits shows none, which leaves the empty
screen at rest a plain border. **The bar costs the window no cell** because it is laid on the border
rather than inside it, and **the corners keep the block's glyphs** because the run it is laid in is
the border's own from one corner to the next.

**The status bar says how far the drawing reaches, or what the selected shape is.** In the idle
state the status row names the application and its version, the footprint of the frame being drawn
(measured by the sink on the way into the buffer, see _The buffer_ in [`model.md`](model.md) — so
the bar and the region speak about the same drawing rather than the one before it), the shape count,
and the viewport origin; a drawing that stamped nothing says `nothing drawn`. When a shape is
selected, the status row instead describes that shape's identity, geometry, and styling: a `Box`
shows label, position, size, stroke, and fill; a `Line` shows identity, position, length,
orientation, and stroke; a `Connector` shows identity, stroke, and both endpoints. Below it, the
command row shows the contextual actions available for that state: in `IDLE`,
`CREATE: [b] Box [l] Line [c] Connector · SELECT: [Tab] Next [Shift+Tab] Prev [Click] Pick` when the
diagram holds shapes (`Condition::HasShapes`), and `CREATE: [b] Box [l] Line [c] Connector` when the
diagram has 0 shapes; in base selection states, `[Ctrl+D] Duplicate · [Del] Delete` is prioritized
immediately before `[Tab] Next [Shift+Tab] Prev · [Esc] Deselect`.

## 3. The state

**The state is a session, the drawing of the last frame, the scroll origin, the selected figures,
and the chrome's own.** The session is what the person is working on, the drawing is what the last
frame put on the screen, the origin is where in the plane that drawing was seen from, the selection
is the shape that drawing answered with, and the chrome's own is what the widgets of the screen hold
between frames — which label of the bar is selected, whether the bar holds the keyboard with its
drop-down open (one coupled state, [#416](https://github.com/andresmoschini/monospace/issues/416)),
and what the message dialog, the open dialog, the save dialog, the export dialog, the text editor,
the custom terminal glyph dialog, and the AI prompt modal hold (`MsgDialogState`, `OpenDialogState`,
`SaveDialogState`, `ExportDialogState`, `TextEditorState`, `GlyphDialogState`, and `AiPromptState`).
**Each of the seven is an `Overlay` of its own state**: down, or up over the state of the widget
inside it, so an overlay that is down holds no buffer, no field and no box. Beside `ai_prompt`,
`AppState` keeps a monotonic `next_ai_request_id: u64` and `active_ai_request_id: Option<u64>` so
cancelling an in-flight AI request invalidates its identifier and ignores any late response. Opening
the text editor selects all the text of the box, and opening the custom terminal glyph dialog over
an existing custom glyph selects it via `select_all()` so typing immediately replaces it. They are
one thing because they change together: a frame that changes one of them changes the others. `New`,
`OpenFile`, and `OpenDemo` mutate the active session in place rather than discarding its history:
`New` runs `Command::Clear`, while `OpenFile` and `OpenDemo` parse the description first and then
run an atomic `Command::Batch([Clear, Import])` step. Each records one reversible `Affected::Whole`
step (clearing selection and any active sub-mode) whenever the diagram changes, acts as a no-op on
the session when the diagram is unchanged, and resets the scroll origin to `(0, 0)` — and on
`OpenFile` and `OpenDemo`, if the loaded diagram is non-empty and its footprint falls completely
outside the initial viewport `[0..w, 0..h)` (when the interior is non-empty), centers the viewport
on that footprint instead. Saving via `SaveFile` writes the description to disk and exporting via
`ExportTextFile` renders the diagram over its footprint to plain text; both leave the session, its
selection, and its history untouched.

**The drawing of the last frame is kept because a click is a question about it.** A click on the
diagram asks which shape decided the position it landed on, and the answer belongs to the drawing
that produced the picture the person saw rather than to one made when the click arrives: the diagram
may have changed since, and a fresh drawing would answer about a picture nobody clicked. The window
the last frame produced is therefore kept and replaced on every frame, and the footprint it reached
is kept beside it because the status bar is drawn after the region and speaks about the same
drawing. **It is not the document** — the diagram is the document, the drawing is one rendering of
it, and keeping it changes nothing about what a person can undo.

**The scroll origin is a free `i16` camera, and each bar's offset is derived from it** (amending
[#176](https://github.com/andresmoschini/monospace/issues/176) for
[#237](https://github.com/andresmoschini/monospace/issues/237)). The view opens at `(0, 0)` and may
move freely anywhere within the `i16` plane (clamping only to `i16::MIN..=i16::MAX` with saturating
arithmetic so coordinates never overflow, including negative origins and centering small diagrams).
Each axis's scrollbar range is derived from
`footprint ∪ first_screen((0, 0), window) ∪ current_viewport(origin, window)`: when the diagram's
footprint and the current viewport both fit inside the first screen, the range has zero span and the
bar collapses (preserving the plain border at rest); when the diagram extends past the first screen
or the camera has panned away, the bar spans the union so wheel scrolling and thumb drags remain
coherent. Removing figures does not snap the camera back to `(0, 0)`. **The offset a bar shows is
derived rather than kept** — the origin counted from the range's first cell — because a person's
place is a place in the plane rather than a distance from a figure. **Single draw per frame**:
because the free camera does not clamp `origin` during `redraw`, each frame traverses the diagram
once through `FootprintSink`, captures `footprint`, and synchronizes both scrollbars from the
captured footprint. **Orthogonal scrollbar updates**: applying a `ScrollOutcome` updates only the
axis it belongs to (vertical scroll updates only `origin.y`; horizontal scroll updates only
`origin.x`) without clobbering the orthogonal axis, and every camera mutation (`pan_by`,
`center_on_footprint`, `ensure_bounds_visible`, `reset_origin`, and `position_after_open`) keeps
`hscroll` and `vscroll` synchronized immediately. **`center_on_footprint` guards an empty
viewport**: when `interior` is `0×0`, centering is a no-op that leaves `origin` untouched; otherwise
it centers on the diagram's footprint or resets to `(0, 0)` when the diagram is empty. **Auto-follow
(`ensure_bounds_visible`)**: after geometry-changing mutations (`Move`, `Resize`, `RotateLine`,
`MoveEndpoint`, creation via `b`/`l`/`c`, and duplication via `Ctrl+D`), the camera shifts `origin`
by the minimal delta along each axis needed to keep the affected shape's bounds (or the moved
endpoint's resolved position) visible inside the viewport, leaving `origin` unchanged when already
visible or while the interior is empty.

**The selection is a set of members and not a rectangle.** The state holds the identities in drawing
order, and what the frame inverts is recomputed from the drawing of each frame: a resize gives the
window another size, a scroll moves the origin, and a command may move a figure, so a rectangle
would mark cells the figure no longer holds while missing the ones it gained. **Every member is a
figure the diagram holds**: after every command the application reconciles the set with the diagram,
so a command that removes a figure drops that member and leaves the rest, and no member left clears
the selection (see §4). A selection no cell of a later drawing records inverts nothing, and a member
the drawing does not record inverts nothing either. **There is no primary member and no cursor**
([#378](https://github.com/andresmoschini/monospace/issues/378)): with the keyboard gesture
deferred, nothing names or traverses one. **A sub-mode requires exactly one member**, so entering
one is not offered while a multi-selection exists. Naming the selection in words is the status bar's
(see §2): one member is described by its identity and geometry, several by their count, both derived
directly from the diagram state rather than stored.

**`Ctrl` plus a left press on a figure toggles it in and out of the selection**
([#378](https://github.com/andresmoschini/monospace/issues/378)). A figure absent from the set joins
it and one already there leaves it; a press on a cell nobody owns changes nothing, and removing the
last member leaves nothing selected. The set is replaced whole by a plain press (§4) or by `Tab` /
`Shift+Tab`, so **no key builds it**: with more than one member the contextual table offers
`SELECT: [Tab] Next [Shift+Tab] Prev · [Esc] Deselect`, and every single-figure editing key is
ignored.

**`Tab` and `Shift+Tab` cycle the selection through the diagram's figures in drawing order**
([#307](https://github.com/andresmoschini/monospace/issues/307)), replacing whatever was selected.
In `IDLE` on a diagram with at least one figure (`Condition::HasShapes`), or while a multi-selection
is active, `Tab` selects the back-most figure (the first shape yielded by `Diagram::shapes()`) and
`Shift+Tab` (`BackTab`) selects the front-most figure (the last shape), both answering
`Reply::Repaint`. While one figure is selected, `Tab` advances selection to the next figure in
drawing order (wrapping from front-most to back-most) and `Shift+Tab` retreats to the previous
figure (wrapping from back-most to front-most). On a single-figure diagram, cycling from
`SELECTED_*` stays on the sole figure and answers `Reply::Consumed` with no repaint or history step.
On an empty diagram, `Condition::HasShapes` is false, cycling is not offered, and `Tab` /
`Shift+Tab` return `Reply::Ignored`.

**`b`, `l`, and `c` create default figures in `IDLE` at the viewport center**
([#308](https://github.com/andresmoschini/monospace/issues/308)). In `IDLE` (`selected == None` and
`sub_mode == None`), pressing `b` creates a 5×5 box with `"light"` stroke, pressing `l` creates a
vertical line of length 5 with `"light"` stroke, and pressing `c` creates a detached connector with
outline (`▷`) and solid (`◀`) arrow terminals and `"light"` stroke. Each figure is positioned at the
viewport center $C = (x_0 + \lfloor W / 2 \rfloor, y_0 + \lfloor H / 2 \rfloor)$, where $(x_0, y_0)$
is the scroll origin and $(W, H)$ is the buffer window size. Creation records a single step that can
be undone via `Session::add` and immediately selects the newly assigned `ShapeId` (`SELECTED_BOX`,
`SELECTED_LINE`, or `SELECTED_CONNECTOR`). When a figure is already selected or an inline sub-mode
is active, `b`, `l`, and `c` are neither offered nor accepted (`Reply::Ignored`).

**`Ctrl+D` duplicates the selected figure displaced by `(+2, +1)`** (amending
[#349](https://github.com/andresmoschini/monospace/issues/349)). In base selection states
(`SELECTED_BOX`, `SELECTED_LINE`, `SELECTED_CONNECTOR`), pressing `Ctrl+D` dispatches
`Action::Duplicate`: for a box, a line, or a detached connector, the selected `Shape` is displaced
by `Delta { dx: 2, dy: 1 }` via `Shape::displaced_by` (saturating safely at `i16` bounds) and added
via `Session::add` (`Command::Add`), assigning a fresh `ShapeId` at the front of the drawing order
(`to_front`). Duplication records a single step that can be undone and immediately moves selection
to the newly created duplicate (`Some(new_id)`). Connectors with at least one `Reference` endpoint
are rejected without mutating the session and report the error via `Action::ShowError`
(`MsgDialogState`). When nothing is selected (`IDLE`) or inside any sub-mode, `Ctrl+D` is neither
offered nor accepted (`Reply::Ignored`), and bare `d` is ignored in base selection states.

**The focus is the chrome's own, and it is not the selection.** Which of the two leaves — the bar
and the diagram region — holds the keyboard is a fact about the chrome, held between frames: it
starts on the region, and **bar focus and an open drop-down are one state**
([#416](https://github.com/andresmoschini/monospace/issues/416)) — focusing the bar always opens its
drop-down, and there is no intermediate state where the bar holds the keyboard with no drop-down
open. A left press on a menu label or open drop-down gives the keyboard to the bar; a left press
anywhere else — the diagram's border, its interior, blank space on row 0 right of `Help`, or the
status bar — closes any open drop-down and returns the keyboard to the region. A single `Esc` while
the bar is open closes the drop-down and returns the keyboard to the region. The region keeps its
outer rectangle beside its interior, because a press on the border gives it the keyboard without
selecting a shape. **The selection's inversion is not a cue for it**: inverting the selected shape
is [#177](https://github.com/andresmoschini/monospace/issues/177)'s, and a focused region looks the
same as an unfocused one. The status bar and blank row-0 space are not leaves: while the bar is
closed, a press there moves nothing; while a drop-down is open, a press there dismisses it without
changing the diagram selection.

**The application keeps no history of its own, and the walk is the session's.** The steps behind and
ahead are the session's, and the state holds no position and no copy of a step: `Session::undo` and
`Session::redo` are one call each, and the next frame is drawn from what the session holds then.
**`Edit > Undo` and `Edit > Redo` read `can_undo` and `can_redo` from the session each frame** while
keeping the same menu labels and geometry, so the chrome stores no copy of either flag. **A walk
selects the figure its step touched**
([#299](https://github.com/andresmoschini/monospace/issues/299)): `Session::affected_by_undo` and
`Session::affected_by_redo` name it before the position moves, and the walk collapses the selection
to that figure — one member, or none when the figure is gone
([#378](https://github.com/andresmoschini/monospace/issues/378)). A figure the resulting drawing
does not hold — an undo of a creation, a redo of a removal — leaves nothing selected, and any active
sub-mode ends either way, because the step may have changed the attribute the sub-mode edits. A
whole-diagram step (`Affected::Whole`, #478) clears the selection instead of naming one figure. The
view does not move: a figure the walk selects off screen stays off screen.

**The sub-mode is an ephemeral interaction state of the diagram region.** When an attribute-specific
interaction mode is entered (`STROKE_SELECT` via `s`, `ORDER_MODE` via `z`, `ENDPOINT_EDIT`
`SubMode::Endpoint(End)` on a connector via `1` or `2`, `TERMINAL_SELECT`
`SubMode::TerminalSelect(End)` via `t` in `ENDPOINT_EDIT`, `LEAVING_SELECT`
`SubMode::LeavingSelect(End)` via `d` in `ENDPOINT_EDIT`, or `ATTACH_SELECT`
`SubMode::AttachSelect { end, target }` via `a` in `ENDPOINT_EDIT` for both detached and
already-attached endpoints), `DiagramState` records `sub_mode: Option<SubMode>`. The sub-mode is
transient: `STROKE_SELECT` exits when a stroke is selected or `Esc` is pressed, while `ORDER_MODE`
(`z`) and `ENDPOINT_EDIT` are continuous — each of their keys performs one action and stays (in
`ENDPOINT_EDIT`, `1` and `2` switch between `End::From` and `End::To` without leaving the sub-mode),
and `Esc` is the key that leaves it. `TERMINAL_SELECT`, `LEAVING_SELECT`, and `ATTACH_SELECT` are
discrete: in `TERMINAL_SELECT`, `1..=8` dispatch `Command::SetEndpointTerminal` and return directly
to `SubMode::Endpoint(End)`, while `9` opens the `GlyphDialogState` overlay (retaining
`SubMode::TerminalSelect(End)` until a valid custom glyph is applied and returns to
`SubMode::Endpoint(End)`); in `LEAVING_SELECT` and `ATTACH_SELECT`, `1..=4` dispatch the command and
return directly to `SubMode::Endpoint(End)`; and `Esc` cancels any of them directly back to
`SubMode::Endpoint(End)`. In `ATTACH_SELECT`, `Tab` and `Shift+Tab` move target candidate focus
without dispatching a command, and `1..=4` confirm by selecting the anchor face. **A sub-mode
requires exactly one member**, so a multi-selection offers none. Losing or changing the selection —
clicking another figure or outside, toggling the figure out of the set, or removing it — drops it
immediately (`sub_mode = None`). While the figure remains selected, transferring focus to the menu
bar or opening an application dialog keeps the sub-mode.

**The frame's interior is kept beside the drawing, for the click's own arithmetic.** A click arrives
as a column and a row of the screen, and the drawing is a window of the plane with an origin of its
own, so what turns one into the other is the rectangle the interior covered on the screen. It is
replaced with the drawing on every frame, and an empty one — a screen too short for the region —
holds no position at all, so a press there answers nothing.

**The configuration is not part of the state.** It is read once, when the application starts, and it
does not change afterwards: what the state holds is the session, the drawing, the selection and the
chrome's own, and the palette of the theme is none of those. **Neither is the glyph catalog the
diagram is drawn with**, which is read once for the same reason, held as `Arc<GlyphCatalog>` on
`AppGlobal` so both frame rendering and background AI validation share one loaded catalog without
rebuilding it per job. `AppGlobal` also carries the injectable `AiTransport` (`UreqTransport`
reusing one `ureq::Agent` over `rustls` / `aws-lc-rs` without `gzip` in production; a failing or
scripted offline `MockAiTransport` in tests) and the `mpsc::Sender<AiJobOutcome>` paired with
`PollAiChannel`. Whether the configuration is what holds that catalog is not settled here. A diagram
does not carry a palette, and a palette does not change because a figure was moved.

**The state survives between frames and nothing else does.** A frame is built from the state and
discarded; the state is what the next frame is built from.

## 4. The action model

**An event becomes a reply, and the action a reply carries is the only thing that changes the
session.** There is no path from an event to the session that does not go through an action, which
is what makes the diagram something a reader can follow: an event arrives, a handler answers it, and
the action the answer carries changes the session or does not.

**A handler answers with a reply, and only `Ignored` gives way.** `Ignored` is "not mine, ask the
next handler"; `Consumed` is "mine, and nothing changed"; `Repaint` is "mine, and the frame is
owed"; `Act(action)` is "mine, and this meaning is carried out before the frame is painted". **"Not
mine" and "mine, and nothing changed" are different answers**, which is what keeps a press the
drop-down trapped from reaching the diagram behind it: a handler that took the event stops the chain
even where it changed nothing. **`Ignored` is not an action that does nothing**: it is the handler
saying the event was not its.

**The chrome's own is the other half of §3, and it is not this rule's.** The widget that owns a part
of it changes that part when the event reaches it — the bar opens its drop-down and moves its
selection — and nothing it changes reaches the session. What a handler says about a change of its
own is `Reply::Repaint`, the frame being owed again. **A leaf is not a meaning**: the keyboard moves
where the event is addressed, and a press that moved it owes the frame even where no handler
answers. The bar's three keys — `F10` toggling the bar open and closed, `Alt` plus a label's
navigation character opening or toggling that label directly, and `Esc` closing the open drop-down
and returning focus to the region in one press — are read by the bar, so the bar is the one handler
that moves the keyboard ([#189](https://github.com/andresmoschini/monospace/issues/189), amended in
[#416](https://github.com/andresmoschini/monospace/issues/416)). **These three are about the screen
and not about what a person means to do**, and undo never holds one: a selection, an open drop-down
and the leaf that holds the keyboard are not what anybody takes back.

**An action that is carried out repaints.** An entry taken closes the drop-down before its meaning
is carried out, so the frame that follows is owed by the action rather than by a second one: a
contextual action taken from the status bar paints whether or not it changed anything, and `Delete`
with nothing selected is not offered, so it is ignored rather than carried out. A handler says
`Reply::Repaint` for a change of its own that carries no meaning — the drop-down opening, the
selection moving — and a key that changed nothing at all answers `Consumed` and owes nothing.

**A click on the diagram selects, and selecting is the same kind of change.** A left press inside
the region's interior selects the shape the drawing records under it, or drops the selection where
nobody owns the cell; what it answers is `Reply::Repaint` when the selection moved and `Consumed`
when it did not. **`Ctrl` held makes the press a toggle**
([#378](https://github.com/andresmoschini/monospace/issues/378)): the figure under the pointer joins
the set if absent and leaves it if present, an unowned cell changes nothing, and a toggle that
changed the set ends any active sub-mode. **No other modifier changes what a press does** — a press
without `Ctrl` is a plain click whatever else it carries — because several terminals reserve `Shift`
plus the mouse for local text selection. **It is not a command**: the session is read and never
changed, no step is recorded, and the editing layer is not reached. A press anywhere else — the bar,
the region's border, the status bar, or any button but the left — is nobody's and the event goes on
to the next handler. The drop-down is asked before the region, so a click it answers never reaches
the diagram.

**A scroll changes the view and not the session.** A wheel turn over the region moves the view by
the helper's step — a tenth of the window, at least one cell — on the axis it reports, and `Alt`
with the wheel moves it across; a press on either bar takes the view to the position it names, and a
drag follows the pointer. What both answer is `Reply::Repaint`, and **only when the origin moved**:
a turn the content refuses and a press where the view already stands leave the screen as it was, but
the bar took the event, so the answer is `Consumed` rather than `Ignored`. **It is not a command**:
the session is read and never changed and no step is recorded, so an undo or a redo walks the
drawing without restoring a view, and the selection survives the scroll because it is an identity
rather than a cell. **The bars are asked before the region**, so a press on the border is the bar's
and not a click on the drawing, and it still gives the region the keyboard, because a press on the
border is the region's. **The `View` menu (`Alt+V`) and its global shortcuts also move the view**
([#237](https://github.com/andresmoschini/monospace/issues/237)): `View > Center View` (`Ctrl+F`)
emits `Action::CenterView` to center on the diagram footprint (or reset to `(0, 0)` when empty),
while `View > Pan Up` (`Alt+↑`), `View > Pan Down` (`Alt+↓`), `View > Pan Left` (`Alt+←`), and
`View > Pan Right` (`Alt+→`) emit `Action::Pan` (2 columns horizontal, 1 row vertical, saturating at
`i16` bounds). All five are registered in `shortcuts` with `Reach::Unclaimed`, so they work across
`IDLE`, selection, multi-selection, and sub-modes without changing selection, sub-mode, or undo
history, remain blocked while any modal overlay is open, keep the contextual status bar free of a
`VIEW:` block, and leave bare `f` free for
[#306](https://github.com/andresmoschini/monospace/issues/306) (Fill). Plain arrows stay what #179
made them.

**A multi-selection is inert to editing actions until a later slice makes an action work on it**
([#378](https://github.com/andresmoschini/monospace/issues/378)). With more than one member the
contextual table offers `SELECT: [Tab] Next [Shift+Tab] Prev · [Esc] Deselect`: `Tab` and
`Shift+Tab` replace the set with the back-most or front-most figure just as from `IDLE`, `Esc`
clears every member and records no step (because a selection is application state and not a
command), and every single-figure editing action — move, resize, rotate, text, stroke, fill, order,
duplicate, delete, invert, the endpoint keys and `Space` — is neither offered nor accepted:
`dispatch_key` answers `Reply::Ignored`, and entering a sub-mode is not offered either. Leaning on
the first member instead would change one of several inverted figures the person cannot pick out,
which is the opposite of offer equals acceptance (#288).

**`Delete` (and `Backspace`) is a contextual key that changes the session via `Command::Remove`.**
It is offered on the contextual status bar as `[Del] Delete` (prioritized right after
`[Ctrl+D] Duplicate` and before `[Tab] Next [Shift+Tab] Prev · [Esc] Deselect`) whenever a figure is
selected (`SELECTED_BOX`, `SELECTED_LINE`, `SELECTED_CONNECTOR`), and either `Delete` or `Backspace`
is dispatched by the diagram region from the active context table as
`Action::Command(Command::Remove { id })`. The session performs the command and records one step,
which is what #181 gives back; the selection stops naming a figure the diagram no longer has, so the
removal leaves nothing selected and the next frame inverts nothing. **The removal is not
confirmed**: until a confirmation dialog arrives, an accidental deletion is given back by `Undo` and
by nothing else. `Delete` and `Backspace` are strictly contextual: with nothing selected (`IDLE`),
or while in an ephemeral sub-mode (`STROKE_SELECT`, `ORDER_MODE`, or endpoint sub-modes), they are
not offered and perform no deletion; and `Delete` is not an entry in the global `Edit` menu.

**`EditText` and text editing change the session via `Command::SetText`.** `EditText` is offered on
the contextual status bar as `TEXT: [Enter] Edit` whenever a box is selected, and pressing `Enter`
opens the text editor overlay without touching the session or recording a step (bare `t` is ignored
on a selected box): the editor is seeded with the box's current text and selects all of it. Saving
from the editor's `Ok` button, `Ctrl+Enter`, or `Ctrl+S` answers
`Action::Command(Command::SetText { id, text })`: it performs the command on the session, and
records a step only if the text changed (saving the same text records no step). Closing the editor
with `Esc` or `Cancel` discards edits without recording a step.

**`InvertTerminals` inverts connector terminals via `Command::InvertTerminals`.** It is offered in
the contextual command line as `INVERT: [x]` between `ENDPOINTS: [1] From [2] To` and `STROKE: [s]`
whenever a connector is selected (`SELECTED_CONNECTOR`), and pressing `x` is dispatched by the
diagram region from the active context table as `Action::Command(Command::InvertTerminals { id })`.
The session performs the command, swapping `from.terminal` and `to.terminal` while leaving `from.at`
and `to.at` unchanged. Exactly one step is recorded in the session unless both endpoints share
identical terminals (#285), in which case no step is recorded. The status row (row 0) displays each
endpoint's terminal name and oriented glyph alongside its position. With a box or line selected,
with nothing selected (`IDLE`), or in an ephemeral sub-mode, `x` is ignored.

**`RotateLine` toggles a line's orientation via `Command::RotateLine`.** It is offered in the
contextual command line as `ROTATE: [r]` between `RESIZE` and `STROKE: [s]` whenever a line is
selected (`SELECTED_LINE`), and pressing `r` is dispatched by the diagram region from the active
context table as `Action::Command(Command::RotateLine { id })`. The session performs the command,
toggling `orientation` between `Orientation::Horizontal` and `Orientation::Vertical` while keeping
`at`, `len`, and `stroke` unchanged. Exactly one step is recorded in the session. The status row
(row 0) immediately updates `Orientation: Horizontal` ↔ `Orientation: Vertical`, and the command row
updates `RESIZE: Shift+←→` ↔ `RESIZE: Shift+↑↓`. Pressing `r` a second time restores the initial
orientation and records a second step; `Undo` restores the prior orientation in a single step. With
a box or connector selected, with nothing selected (`IDLE`), or in an ephemeral sub-mode, `r` is
ignored.

**`SetEndpointTerminal` sets an endpoint's terminal style via `Command::SetEndpointTerminal`, and
`[9] Glyph` opens `GlyphDialogState`.** It is offered in the contextual command line as
`TERMINAL: [1] Arm ─ [2] Solid ▶ [3] Outline ▷ [4] Arrow → [5] Ptr ► [6] SmSol ▸ [7] SmOut ▹ [8] ASCII > [9] Glyph · [Esc] Cancel`
whenever `TERMINAL_SELECT` (`SubMode::TerminalSelect(End)`) is entered by pressing `t` in
`ENDPOINT_EDIT` (`SubMode::Endpoint(End)`). Pressing `1..=8` dispatches the command naming the
selected connector, the active endpoint (`End::From` or `End::To`), and the chosen preset (`Arm` or
one of the seven catalog symbol styles), and transitions back to `SubMode::Endpoint(end)`. Pressing
`9` dispatches `Action::EditEndpointGlyph`, opening the `GlyphDialogState` overlay seeded with the
active endpoint's current custom glyph (selected via `select_all()` so typing replaces it) while
retaining `SubMode::TerminalSelect(end)`. `GlyphDialogState` validates its single-line field inline
with `Glyph::new(...)` on `Ok` or `Enter`: an empty or invalid string keeps the dialog open with an
inline error below the input (cleared on the next edit, returning focus to the input with the cursor
at the end); a valid single glyph closes the dialog and emits
`Action::SetEndpointGlyph { id, end, glyph }`, which applies `Command::SetEndpointTerminal` (opening
`MsgDialogState` via `Action::ShowError` on any defensive `PerformResult::Invalid`) and transitions
back to `SubMode::Endpoint(end)`. Pressing `Esc` or `Cancel` inside the glyph dialog closes it
without mutating the session. The session performs the command, replacing `endpoint.terminal` while
leaving position `at`, anchor offset, and relative standoff `out` unchanged. Exactly one step is
recorded in the session unless the endpoint already carried the chosen terminal (#285), in which
case no step is recorded. Pressing `Esc` in `TERMINAL_SELECT` cancels the selection, restores
`SubMode::Endpoint(end)`, and records zero steps. While in `TerminalSelect`, any key not offered is
ignored (`Reply::Ignored`) and falls through to unclaimed universal shortcuts.

**`DetachEndpoint` detaches an attached connector endpoint via `Command::DetachEndpoint`.** It is
offered in the contextual command line as uncategorized `[0] Detach` whenever the active endpoint in
`ENDPOINT_EDIT` (`SubMode::Endpoint(End)`) is attached (`Condition::EndpointAttached`), placed after
`OUT: [+] [-]` (and after `[r] Reset` when offset or out is non-zero) and before `TERMINAL: [t]`.
Pressing `0` dispatches the command naming the selected connector and active endpoint, converting
the endpoint to an absolute canvas point frozen at its resolved position with
`reference.anchor.leaving()`. Exactly one step is recorded in the session unless the endpoint is
already detached or does not resolve (#285), in which case no step is recorded. The status bar
immediately transitions to the detached layout on the next frame while maintaining
`SubMode::Endpoint(end)` focus.

**`SetEndpointLeaving` sets a detached endpoint's leaving direction via
`Command::SetEndpointLeaving`.** It is offered in the contextual command line as
`LEAVING: [1] ↑ North [2] → East [3] ↓ South [4] ← West · [Esc] Cancel` whenever `LEAVING_SELECT`
(`SubMode::LeavingSelect(End)`) is entered by pressing `d` in `ENDPOINT_EDIT` on a detached endpoint
(`Condition::EndpointDetached`). Pressing `1..=4` dispatches the command naming the selected
connector, the active endpoint (`End::From` or `End::To`), and the chosen `Direction`, and
transitions back to `SubMode::Endpoint(end)`. The session performs the command, updating `leaving`
while leaving position `at` and `terminal` unchanged. Exactly one step is recorded in the session
unless the endpoint already held the chosen leaving direction (#285), in which case no step is
recorded. Pressing `Esc` cancels the selection, restores `SubMode::Endpoint(end)`, and records zero
steps. While in `LeavingSelect`, any key not offered is ignored (`Reply::Ignored`) and falls through
to unclaimed universal shortcuts.

**`AttachEndpoint` attaches or directly re-hangs an endpoint to an existing box or line via
`Command::Hang`.** It is offered in the contextual command line as `ATTACH: [a]` whenever at least
one attachable shape exists (`Condition::AttachableEndpoint`) — for both detached endpoints (placed
after `LEAVING: [d]`) and already-attached endpoints (placed after `[0] Detach`, enabling direct
re-hang in a single reversible step without detaching first) — before `TERMINAL: [t]`. Pressing `a`
enters `ATTACH_SELECT` (`SubMode::AttachSelect { end, target }`) with `target` focusing the first
candidate shape in drawing order. In `AttachSelect`, row 0 formats
`ATTACH for <n>. <From|To> of Connector #<id> · <endpoint_at> · Target: <Box|Line> #<target> · <i> of <count>`
and row 1 formats
`TARGET: [Tab] Next [Shift+Tab] Prev · ANCHOR: [1] Top [2] Right [3] Bottom [4] Left · [Esc] Cancel`.
Candidate focus is moved by keyboard (`Tab` advances to the next candidate in drawing order and
`Shift+Tab` retreats, wrapping at both ends) and by mouse (clicking an attachable shape on the
canvas focuses it without confirming). Digits `1..=4` confirm by selecting the anchor face (`Top`,
`Right`, `Bottom`, `Left`), dispatching `Command::Hang { id, end, target, anchor }`, and
transitioning back to `SubMode::Endpoint(end)`. The attachment sets `offset = Delta::ZERO` and
`out = 0`, preserves the terminal, and derives the leaving direction from `anchor.leaving()`.
Exactly one step is recorded in the session unless the endpoint already hangs from the same target
and anchor with zero offset and standoff, the target is absent or is a connector, or the result
produces an equal shape (#285), in which case no step is recorded. Pressing `Esc` cancels the
selection, restores `SubMode::Endpoint(end)`, and records zero steps. While in `AttachSelect`, any
key not offered is ignored (`Reply::Ignored`) and falls through to unclaimed universal shortcuts.

**`SelectNext` and `SelectPrevious` cycle the selection without touching the session.** Offered in
`IDLE` when `Condition::HasShapes` holds, in `MULTI_SELECTION` as
`SELECT: [Tab] Next [Shift+Tab] Prev` preceding `[Esc] Deselect`, and in `SELECTED_BOX`,
`SELECTED_LINE`, and `SELECTED_CONNECTOR` as uncategorized `[Tab] Next [Shift+Tab] Prev` immediately
after `[Ctrl+D] Duplicate · [Del] Delete` and before `[Esc] Deselect`. `Tab` dispatches
`ContextMeaning::SelectNext` and `Shift+Tab` (`BackTab`) dispatches
`ContextMeaning::SelectPrevious`. Neither action modifies session history or records an undo step.
While an inline sub-mode (`STROKE_SELECT`, `ORDER_MODE`, `ENDPOINT_EDIT`, `TERMINAL_SELECT`,
`LEAVING_SELECT`) is active, `Tab` and `Shift+Tab` are not offered and return `Reply::Ignored` (in
`ATTACH_SELECT`, they cycle target candidate focus instead). While a modal overlay (`DialogFrame`)
is open, keyboard routing directs `Tab` and `Shift+Tab` to dialog widget focus traversal
([#304](https://github.com/andresmoschini/monospace/issues/304),
[#311](https://github.com/andresmoschini/monospace/issues/311)), never reaching the diagram region.

**`Duplicate` clones the selected figure displaced by `(+2, +1)` via `Command::Add` and guards
attached connectors.** It is offered on the contextual status bar as `[Ctrl+D] Duplicate`
immediately before `[Del] Delete · [Tab] Next [Shift+Tab] Prev · [Esc] Deselect` whenever a figure
is selected (`SELECTED_BOX`, `SELECTED_LINE`, `SELECTED_CONNECTOR`), and pressing `Ctrl+D` is
dispatched by the diagram region as `Action::Duplicate`. Carrying out `Action::Duplicate` calls
`DiagramState::duplicate_selected`: if the selected shape is a connector with at least one
`EndpointAt::Reference` endpoint, duplication is rejected without mutating the session and reports
via `Action::ShowError("Cannot duplicate a connector with attached endpoints")` (`MsgDialogState`);
otherwise the selected `Shape` is displaced by `Delta { dx: 2, dy: 1 }` via `Shape::displaced_by`
(saturating safely at `i16` bounds), added via `Session::add` (`Command::Add`) at the front of the
drawing order, and immediately selected (`Some(new_id)`). Exactly one step is recorded in the
session, and `Undo` gives back the duplicate in a single step. `Duplicate` is strictly contextual:
with nothing selected (`IDLE`), or while in an ephemeral sub-mode (`STROKE_SELECT`, `ORDER_MODE`,
`ENDPOINT_EDIT`), it is not offered and performs no duplication; bare `d` is ignored in base
selection states.

**Sub-modes dispatch contextual keys and let unclaimed shortcuts pass through.** While an ephemeral
sub-mode (such as `STROKE_SELECT`) is active:

1. Keys offered by the sub-mode are handled directly by the region widget: in `STROKE_SELECT`,
   `1..=5` apply a stroke and exit, and `Esc` cancels; in `ORDER_MODE`, `PageUp`, `PageDown`, `Home`
   and `End` perform one order command and stay, and `Esc` leaves the sub-mode.
2. Any key the context table does not offer answers `Reply::Ignored`. The routing chain in
   `callbacks::route` offers the event to `shortcuts::handle_unclaimed`, allowing universal
   shortcuts (`Ctrl+Z` Undo, `Ctrl+Shift+Z` and `Ctrl+Y` Redo, `Ctrl+S` Save, `Ctrl+Q` Quit,
   `Ctrl+N` New, `Ctrl+O` Open, `Ctrl+F` Center View, and `Alt+↑`/`Alt+↓`/`Alt+←`/`Alt+→` Pan) to be
   carried out without coupling the context table to the shortcut table. Keys unclaimed by any layer
   are ignored by the application (`Control::Continue`), preserving the active sub-mode and canvas
   state without unwanted mutation. The forced exit `Ctrl+Shift+Q` is `Reach::Always` and is
   answered before the region, so it is not part of this rule. A history walk selects the figure a
   single-target step touched — or clears selection for a whole-diagram step (`Affected::Whole`,
   #478) — and drops any active sub-mode
   ([#299](https://github.com/andresmoschini/monospace/issues/299)).

**A sub-mode ends when the thing it edits stops being the thing selected, and a walk ends it whether
that changed or not.** A click that changes the selection — another figure, or no figure at all —,
or removing the selected figure, drops it (`sub_mode = None`), and so does a history walk
([#299](https://github.com/andresmoschini/monospace/issues/299)), even when it selects the figure
that was already selected: the step may have changed the very attribute the sub-mode edits. While
the figure remains selected, moving keyboard focus to the menu bar or opening an application-level
overlay (`Save`, `Open`, `About`, `ShowError`) preserves the active sub-mode, resuming it when focus
returns to the diagram. A dialog that belongs to the sub-mode itself is not an application-level
overlay and does not end it either.

**The four arrows move what is selected, dispatched as `Command::Move`.** A press of an arrow while
the region holds the keyboard and a box, a line, or a connector with at least one fixed endpoint is
selected displaces the selected figure one cell along the arrow's own axis: the contextual table
mints `Action::Command(Command::Move { id, by })` naming the selected figure and the arrow's delta.
A connector follows through its fixed endpoints only, so its attached endpoints stay on the figures
they hang from and the connector stretches. When both of a connector's endpoints are attached,
whole-figure movement is not offered (`MOVE: ↑↓←→` is restricted to a connector with a fixed
endpoint) and bare arrows are ignored (`Control::Continue`): there is nothing fixed to move, and
such a connector edits its geometry endpoint-by-endpoint in `ENDPOINT_EDIT`
(`SubMode::Endpoint(End)`). **One press is one `Command::Move` and one step**, so `Undo` gives back
one cell per press. **The selection survives**, because the figure is still there one cell along,
and the next frame inverts the cells it now owns. **An arrow with nothing selected ignores the key**
(`Control::Continue`) and dispatches no command: the selection is what the arrow is about, and the
bar offers only selection while nothing is selected. **The arrows are the region's only while it
holds the keyboard**, and the application names no position and clamps nothing — what a displacement
does to a reference is `docs/diagram-model.md` §4's, and moving a figure past a viewport edge
auto-follows `origin` by the minimal delta so the figure stays visible.

**`Shift` with cursor keys resizes the selected figure, dispatched as `Command::Resize`.** A press
of `Shift` plus an arrow while the region holds the keyboard and a box is selected resizes the box
by one cell: `Shift+→` widens, `Shift+←` narrows, `Shift+↓` heightens and `Shift+↑` lowers it,
anchored at its top-left corner `at`. While a line is selected, `Shift+←→` resizes a horizontal line
and `Shift+↑↓` resizes a vertical line along its orientation; the arrow across the orientation is
ignored (`Control::Continue`) and performs no command. While a connector is selected, all four
arrows are ignored (`Control::Continue`) and perform no command, just as with nothing selected. The
contextual table mints `Action::Command(Command::Resize { id, by })` naming the selected figure and
delta. **One press is one `Command::Resize` and one step**, so `Undo` gives back one cell per press.
**The selection survives**, and the next frame draws the figure at its new size with the new cells
inverted. **`Shift` with an arrow with nothing selected ignores the key (`Control::Continue`) and
performs no command**, leaving it unhandled. **Resizing is the region's only while it holds the
keyboard**, and only `Shift` acts — no other modifier combination (`Ctrl`, `Alt`) resizes. While a
box is at its minimum size (2×2), or a line is at its minimum length (1) or already 0 and asked to
shrink, the command is still dispatched and leaves the figure unchanged, so **the frame is owed and
no step is recorded** (#285): the bar and the region decide whether the key applies, and the session
decides whether it changed anything.

**`z` opens the layer order sub-mode and its four keys move the selected figure, dispatched as
`Command::Forward`, `Command::Backward`, `Command::ToFront` and `Command::ToBack`.** `PageUp` moves
the figure one place toward the front, `PageDown` one place toward the back, `Home` to the front and
`End` to the back. **Each press is one command and one step**, so one `Undo` reverses one press; an
absolute move is one command rather than a loop, so `Home` is one step even when the figure crosses
several places. The sub-mode is continuous: the keys perform their command and stay, and `Esc`
leaves it without changing the order. **The bar and the region decide whether the key applies, and
the session decides whether it changed anything** (#285): at the front, `PageUp` and `Home` are
still offered and still dispatched, and the command returns `None`, so the frame is owed and no step
is recorded. The status row reports
`LAYER ORDER for <Kind> #<id> · Position: <k> of <N> · Behind: <k-1>, Ahead: <N-k>`, where `<k>` is
`place_of(id) + 1`, and the command row offers
`ORDER: [Home] Front [End] Back [PgUp] Forward [PgDn] Backward · [Esc] Done`. **The selection
survives every move**, because the figure is still there under the same identity.

**Undo and Redo are the actions that give a step back.** Each is reached by a key and by the Edit
menu's entry, and both apply that same action rather than a code path each: `Ctrl+Z` and **Undo**,
`Ctrl+Shift+Z` (with `Ctrl+Y` as an unclaimed alias) and **Redo**. **The application keeps no
position**, so each action asks the session to walk one step rather than naming where to go; at
either end the session answers with itself, and a press of `Ctrl+Z`, `Ctrl+Shift+Z`, or `Ctrl+Y`
there changes nothing, leaves selection and any active sub-mode alone, and still owes the frame,
because the shortcut stays `Reach::Unclaimed` and the action was carried out. Crossing a
single-target step selects its figure if present and nothing otherwise; crossing a whole-diagram
step (`Affected::Whole`, #478) clears selection provisionally; both end any active sub-mode and
preserve the view. **The Edit entries keep their labels and positions while reflecting what the walk
can give back** ([#231](https://github.com/andresmoschini/monospace/issues/231)): `Edit > Undo` is
disabled when `!can_undo` and `Edit > Redo` is disabled when `!can_redo`. A disabled entry is drawn
with `Modifier::DIM` across the whole row, is never selected or reversed (opening `Edit` lands on
the first enabled entry or `None` when both are disabled), and ignores activation by keyboard or
mouse with the drop-down kept open (`Reply::Consumed`).

**The two walks are shortcuts nobody has claimed**, so an open drop-down does not keep them: the
history walks behind the menu and the menu stays open. Nothing in the bar's own vocabulary is
`Ctrl+Z`, `Ctrl+Shift+Z`, or `Ctrl+Y` either, so there is no conflict for the chrome to settle
today. **A terminal that reports `Ctrl+Shift+Z` as `Ctrl+Z` reports the undo**, and no event tells
the two apart, so `Ctrl+Y` and the Edit menu's entry are the ways to redo there.

**The way out is one answer.** It is reached by the shortcut the menu shows and by the menu's own
entry, and both answer the same `Reply::Quit` rather than a code path each: the entry and the key
become the same thing before anything acts on them, so the two cannot disagree about what the way
out is.

**`About` and `ShowError` are the chrome's own, and they change no session.** Taking `Help > About`
is the action `About`, and an operation that cannot do what the person asked for — including any
`CommandError` returned by `Session::try_perform`, rejecting duplication of a connector with
attached endpoints, and I/O or parse failures from `OpenFile`, `OpenDemo`, `SaveFile`, and
`ExportTextFile` — answers `ShowError(String)` with the text of the failure; both open the
framework's message dialog — one overlay for the whole application, so a second message replaces the
first rather than stacking over it — and record no step: there is no command applied and no drawing
changed, so the session, selection, and history are exactly what they were. An error's text is
wrapped on word boundaries to the dialog's inner width before it is handed over, and the dialog
grows in height to fit the lines it holds up to the region's size. The dialog runs its own focus
while it is up, and the keyboard is left on the region, where it is given back when the dialog
closes.

**`New` and `Open Demo` mutate the active session as reversible whole-diagram steps.** Taking
`File > New` or pressing `Ctrl+N` is the action `New`, which executes `Command::Clear` on the active
session via `Session::try_perform` and resets the scroll origin to `(0, 0)` (even on an
already-empty panned canvas): when the diagram holds shapes, it clears the canvas, drops selection
and any active sub-mode, and records one `Affected::Whole` step that `Ctrl+Z` restores; when the
canvas is already empty, it is a no-op on the session and records no step. Taking `File > Open Demo`
is the action `OpenDemo`, which parses the built-in demonstration first and applies it via an atomic
`Command::Batch([Clear, Import])` step, clearing selection and any active sub-mode, resetting the
scroll origin to `(0, 0)` (and centering on the footprint if a non-empty diagram falls completely
outside the viewport at `(0, 0)`), and recording one reversible `Affected::Whole` step; on parse
failure, the active session stays intact and reports via `ShowError(String)`.

**`Open` is the chrome's own, and `OpenFile` is the load.** Taking `File > Open` or pressing
`Ctrl+O` is the action `Open`, which opens the prompt without touching the session; accepting the
dialog closes it and answers `OpenFile(String)` with the path typed in the field. Carrying out
`OpenFile(String)` reads and parses the file before touching the session: on success it applies the
loaded diagram atomically via `Command::Batch([Clear, Import])`, clearing selection and any active
sub-mode, resetting the scroll origin to `(0, 0)` (and centering on the footprint if a non-empty
diagram falls completely outside the viewport at `(0, 0)`), and recording one reversible
`Affected::Whole` step; on any read or parse failure it leaves the active session untouched and
opens the message dialog via `ShowError(String)`.

**`Save` is the chrome's own, and `SaveFile` is the write.** Taking `File > Save` or pressing
`Ctrl+S` is the action `Save`, which opens the prompt without touching the session; accepting the
dialog closes it and answers `SaveFile(String)` with the path typed in the field. Carrying out
`SaveFile(String)` serializes the session's diagram and writes it to the path: on success the file
is written and the current session, selection, and history remain untouched; on any failure it
leaves the current session untouched and opens the message dialog via `ShowError(String)`.

**`ExportText` is the chrome's own, and `ExportTextFile` is the write.** Taking
`File > Export as Text` is the action `ExportText`, which opens the prompt without touching the
session; accepting the dialog closes it and answers `ExportTextFile(String)` with the path typed in
the field. Carrying out `ExportTextFile(String)` measures and renders the session's diagram over its
footprint (or produces `""` for an empty diagram) and writes the plain text to the path: on success
the file is written and the current session, selection, and history remain untouched; on any failure
it leaves the current session untouched and opens the message dialog via `ShowError(String)`.

**`CopyMarkdown` copies the diagram as fenced Markdown via `global_clipboard()` and OSC-52.** Taking
`Edit > Copy as Markdown` or pressing `Ctrl+Shift+M` (or its terminal-safe alias `Alt+M`, which
avoids colliding with `Alt+F`, `Alt+E`, `Alt+V`, and `Alt+H` menu mnemonics) is the unclaimed global
action `CopyMarkdown`. Carrying out `CopyMarkdown` renders the session's diagram over its tight
footprint using the same `&global.catalog`-backed helper as `ExportTextFile`: when the diagram has
nothing drawn, it returns silently without touching the clipboard sink; otherwise, it wraps the
plain text in a fenced Markdown block with the `text` info string (normalizing `\r\n`, stripping one
trailing newline, and choosing `max(3, longest_backtick_run + 1)` backticks to escape any backtick
runs inside the diagram) and passes it to `AppGlobal`'s injectable `ClipboardSink` (which in
production updates `rat_widget::text::clipboard::global_clipboard()` and emits an OSC-52 sequence
`\x1b]52;c;<base64>\x07` encoded with pure `std` RFC 4648 Base64 to standard output). A successful
copy is silent and leaves the session, selection, and history untouched; any rendering, clipboard,
or OSC-52 error opens the message dialog via `ShowError(String)`.

**`NewFromAi`, `ModifyWithAi`, `OpenAiContextual`, `SubmitAi`, and `CancelAi` drive background AI
generation and modification via the Studio Worker (`POST /api/generate`).** Taking
`File > New from AI` emits `NewFromAi` (`AiMode::Replace`); taking `Edit > Modify with AI` (disabled
when `shape_count() == 0`) emits `ModifyWithAi` (`AiMode::Modify`); pressing `Ctrl+J`
(`Reach::Unclaimed`) emits `OpenAiContextual`, opening `Modify` when the diagram has shapes or
`Replace` when empty. Inside `AiPromptState`, the prompt is capped at 1,000 characters, empty
submissions are refused locally, the profile selector cycles `luna-medium`, `luna-low`, and
`mini-low`, `Ctrl+Enter` and `Ctrl+S` (or `Generate`) emit `SubmitAi`, and the 2-line footer enables
`Wrap { trim: true }` so hints and error messages wrap instead of truncating. Submitting allocates a
fresh monotonic `request_id: u64`, serializes `currentDiagram` (capped at 20,000 characters) in
`Modify` mode, and spawns a worker thread via `std::thread::Builder` wrapped in `catch_unwind`
(handling thread-spawn errors synchronously so `in_flight` never deadlocks). While a request is in
flight, the open modal blocks edits, resubmits, menus, and diagram mutations while `Ctrl+Shift+Q`
still exits immediately, and pressing `Esc` or clicking `Cancel` closes the modal and emits
`CancelAi` to clear `active_ai_request_id` so any late `AppEvent::Ai` carrying an old `request_id`
is silently ignored. The client reads `candidate` (ignoring server `telemetry`/`effort` fields),
preserves real transport error details on `TransportError::Unreachable`, and runs core-aligned
validation: raw-JSON `strip_null_fields`, `normalize_next_id`, and duplicate shape-id detection;
`monospace_description::parse` first; then typed semantic diagnostics on `(&Diagram, &GlyphCatalog)`
querying `GlyphCatalog` dynamically for standalone strokes and connector symbol styles, checking box
minimum `2×2` and label overflow via `Text::width()`/`Text::height()`, allowing alphanumeric `fill`
and negative `i16` coordinates, checking broken or connector-to-connector references, and enforcing
`<= 65_535` footprint span per axis (without a throwaway proof-render), with at most one automatic
repair round (`<= 20,000` / `<= 2,000` characters) and never sending `occupied`. When a matching
`AppEvent::Ai` succeeds, the modal closes, the diagram is applied atomically in one Undo step via
`Command::Batch([Clear, Import])` (defensive `PerformResult::Invalid` opens `MsgDialogState` via
`Action::ShowError`), and `center_on_footprint()` runs only in `Replace` mode (`Modify` preserves
the viewport `origin`). When a matching request fails, flight unlocks and the modal stays open with
the prompt and profile intact, rendering the error inline in the wrapped footer (no toast and no
`MsgDialogState`).

**A meaning that is carried out leaves the keyboard on the region.** `Undo`, `Redo`, `CenterView`,
`Pan`, `Command`, `Duplicate`, `About`, `New`, `Open`, `OpenFile`, `OpenDemo`, `Save`, `SaveFile`,
`ExportText`, `ExportTextFile`, `CopyMarkdown`, `NewFromAi`, `ModifyWithAi`, `OpenAiContextual`,
`CancelAi`, `SubmitAi`, `ShowError`, `EditText`, `EditEndpointGlyph`, and `SetEndpointGlyph` are
asked for with the keyboard on the bar and leave nothing to do there — a walk changes what the
drawing shows, a removal takes out what was selected, a move displaces it, and the dialog takes the
whole screen while it is up — so carrying them out puts the leaf back where the person is looking,
and the drop-down the bar was showing closes with it. **Only two things are not that**: a change of
the screen, which is `Reply::Repaint` and not a meaning, and the way out, which is not carried out
at all. The rule is one place and not a line in each action (rule 13 of
[#189](https://github.com/andresmoschini/monospace/issues/189)).

**`Ctrl+Shift+Q` is not the way out.** It is the forced exit: it ends the application whatever the
state is, and it is the same `Reply::Quit` with `forced` set — the difference is not a second answer
but whether the application may ask before it goes, which is #189's. `Ctrl+C` is the universal copy
shortcut of any text field, and the text editor is the application's first field, so the forced exit
uses `Ctrl+Shift+Q` to keep copy working while remaining a forced exit that cannot be intercepted.
**It is a shortcut like the way out, and it differs in one thing — its reach.** Every shortcut is a
row of one table, and a row says how far the row reaches: a shortcut that reaches everything is
answered before any handler, so a drop-down that is open and holds the keyboard, and the dialog that
takes every other key, are not asked first; a shortcut nobody has claimed is answered after the
chrome, so a key the widget uses stays the widget's. A forced exit that reached the chrome as a key
would be answered by the chrome, and the point of it is that it is answered by nothing.

**The chrome's own keys are the chrome's.** While a drop-down is open, the arrows that move across
labels and entries, `Enter` and enabled navigation characters that take an entry, and re-activating
the open top-level label belong to the widget (with the bar handler closing focus on re-activation
and owning `F10`, `Alt` plus a label's navigation character, and `Esc`,
[#416](https://github.com/andresmoschini/monospace/issues/416)). What the application answers to is
a **shortcut**: a key that means an action, with a reach that says whether anything may consume it
first. The table of shortcuts is the application's own, and the menu draws the shortcut of an entry
rather than answering to it. **A leaf's handler answers the keys it owns, so not every key is a row
of that table**: the bar answers its own three, and the region answers whatever keys its unified
contextual table (`crates/monospace/src/context_table.rs`, documented across §4 and in
[`contextual-ui.md`](contextual-ui.md)) offers for the active state and sub-mode — shape creation,
selection cycling, direct geometry and attribute editing, sub-mode triggers and controls,
duplication, deletion, and deselection — while it holds the keyboard. The handler is handed the
focus along with its own state, as the bar already is, and the table's two reaches say how far a
shortcut is asked rather than which leaf answers it.

**The table of shortcuts and the menu are two places that can disagree.** The menu shows the
shortcut of each entry on the right of it, and the application answers to the shortcut with a table
of its own (where an entry may also carry key-chord aliases such as `Ctrl+Y` for `Redo` and `Alt+M`
for `CopyMarkdown` without duplicating the menu label). **Four Edit meanings are written in both** —
the menu draws `Ctrl+Z`, `Ctrl+Shift+Z`, `Ctrl+Shift+M`, and `Ctrl+J`, and the table answers `Undo`,
`Redo`, `CopyMarkdown`, and `OpenAiContextual` (plus `Ctrl+Y` and `Alt+M` aliases) — so the two
places can disagree about them, and nothing checks that they do not. (Contextual actions such as
`Delete` are offered exclusively in the status bar's command row and dispatched by the region,
leaving the global shortcut table for application-wide shortcuts). Joining them is left open in §8.

**An error is reported once, and the loop does not spin on it.** The framework hands a failure to
the application's handler and takes back a control; answering with the failure again is the
framework re-queueing the same failure for ever. So the handler ends the loop and keeps the failure,
and the failure is written out with the terminal back — writing it while the loop holds the screen
would put it where the next frame paints over it.

## 5. What the framework owns

**The terminal is the framework's.** It takes the screen when the application starts and gives it
back when it ends, and it gives it back even when a panic unwinds through the loop. There is nothing
of ours in that promise, and so there is nothing of ours to test: the repository says so rather than
claiming a test it does not have.

**The loop is the framework's.** It reads the terminal, hands the application an event, asks what to
do about it, and paints a frame when the reply owes it. The application answers four questions —
what to do at the start, what to paint, what to do about an event, and what to do about a failure —
and the loop owns everything else about when they are asked.

**The widgets are the framework's.** The menu bar, the drop-down it opens, the `MsgDialog` the
message dialog is drawn in, the `DialogFrame` and `TextInput` of the open, save, export, and custom
terminal glyph dialogs, and the `DialogFrame` and `TextArea` of the text editor and the AI prompt
modal are widgets, and what they look like, how they are drawn and which keys they answer to are
theirs. So is the rectangle a click is tested against: the widget knows where its labels are only
once it has been drawn, and a click is tested against the areas of the frame before it.

**The scrollbar is the framework's.** The bar is the helper's, with its own symbols, style and
thumb, its own mapping from a cell of the track to an offset, and its own reading of the wheel and
of a drag. The application says which axes carry one, where it sits and that it collapses where the
content fits, and derives the offset it shows from the origin; what the bar looks like and what a
press on it means are not this layer's.

**`Alt` addresses a top-level label directly**, and it is not a second menu: the bar resolves `Alt`
plus a label's navigation character against its label list to focus the bar and open that label's
drop-down in one press — or close it and return focus to the region if that label is already open
([#416](https://github.com/andresmoschini/monospace/issues/416)) — without forwarding a bare
character into an open drop-down. A combination that names no label changes nothing and moves no
keyboard.

**`F10` toggles the menu bar open and closed.** It is the key every terminal reports, where a bare
`Alt` is not one — the framework asks for the terminal's extended keys only off Windows, and a
terminal that does not answer sends nothing for `Alt` alone — so `F10` opens the bar and its
selected label's drop-down from the region, and closes the drop-down returning focus to the region
when pressed again while open ([#416](https://github.com/andresmoschini/monospace/issues/416)).

**The drawing is the framework's and the core's.** The buffer, the layout and the styles the chrome
is drawn with are the framework's, and the application names them rather than writing them. The
cells inside the region are the core's, drawn into a `monospace_core::Buffer` the application owns:
it chooses the window, keeps the buffer the last frame produced, and copies its cells into the
framework's buffer one at a time.

## 6. Deliberately unresolved

- **The colors of the chrome.** They are the theme's, and the theme is the framework's, so what the
  chrome looks like is a question about the palette and not about the application. The light palette
  is still open: [#189](https://github.com/andresmoschini/monospace/issues/189) keeps the dark
  BASE16 theme and reads it once, and the change that adds a configuration chooses.
- **The pop-up.** The dialog that asks for a confirmation is still open:
  [#189](https://github.com/andresmoschini/monospace/issues/189) ships About only, settling the
  three states of a control and the geometry, and a confirmation uses `DialogFrame` when a later
  change adds it.
- **The width of a glyph.** The core assumes a glyph occupies one cell and computes no width, and
  the chrome inherits that: a glyph that is not one cell wide is not this layer's problem.

## 7. Properties worth testing

- The bar is at the top and the status bar is at the bottom.
- The region between them takes the rest of the screen, whatever its size.
- The bar's row is drawn on every frame.
- A region that stops being drawn does not keep what was last in it.
- `Alt` plus a label's navigation character focuses the bar and opens that label's drop-down (or
  closes it if that label is already open), and a combination that names no label changes nothing;
  `F10` toggles the bar and its selected drop-down open and closed.
- The diagram region holds the keyboard at startup, and bar focus and an open drop-down are one
  state; a left press on a label opens its drop-down, a press on the border gives the region the
  keyboard without selecting a shape, and a press on blank row-0 space or the status bar does
  nothing when closed and dismisses an open drop-down without changing the selection. A single `Esc`
  closes the open drop-down and gives the keyboard back to the region; `Esc` in the region drops the
  active selection and owes a repaint, or changes nothing when nothing is selected.
- Re-activating the already-open top-level label (bare navigation character or double-click) closes
  the drop-down and returns focus to the region.
- The control the keyboard is on is drawn in reverse video over the theme's colors, and the region
  has no focus cue of its own.
- A drop-down leaves the region byte-identical when it closes.
- A drop-down is not erased by the region being painted after it.
- `Help > About` and `ShowError` open the message dialog, replace whatever it held, change no
  session and record no step; an error's text is wrapped to the dialog's inner width and the dialog
  grows to the lines of its message.
- `File > Open` and `Ctrl+O` open the open dialog with an empty field holding the focus; accepting
  it closes the dialog and mints `OpenFile(path)`, and `Cancel` or `Esc` closes it.
- `File > Save` and `Ctrl+S` open the save dialog with an empty field holding the focus; accepting
  it closes the dialog and mints `SaveFile(path)`, and `Cancel` or `Esc` closes it.
- `File > Export as Text` opens the export dialog with an empty field holding the focus; accepting
  it closes the dialog and mints `ExportTextFile(path)`, and `Cancel` or `Esc` closes it.
- `File > New` and `Ctrl+N` apply `New` via `Command::Clear` on the active session and reset the
  scroll origin to `(0, 0)` (even on an already-empty panned canvas): on a non-empty canvas they
  clear the diagram, drop selection and any active sub-mode, and record one `Affected::Whole` step
  that `Undo` restores and `Redo` clears again; on an empty canvas they are a no-op on the session
  and record no step (`!can_undo()`).
- `File > Open Demo` applies `OpenDemo` by parsing the built-in demonstration and running an atomic
  `Command::Batch([Clear, Import])` step on the active session, clearing selection and any active
  sub-mode, resetting the scroll origin to `(0, 0)` (and centering on the footprint if a non-empty
  diagram falls completely outside `[0..w, 0..h)`), and recording one `Affected::Whole` step that
  `Undo` restores and `Redo` re-applies; on failure the active session stays untouched and
  `ShowError` opens the error dialog.
- Launching with no arguments starts with a blank diagram (`nothing drawn`).
- An overlay (the message dialog, the open dialog, the save dialog, the export dialog, the text
  editor, the custom terminal glyph dialog, or the AI prompt modal) is drawn last of all, sets the
  terminal's screen cursor when a field or buffer holds the focus, and leaves the region
  byte-identical when it closes.
- `Esc` and `Ok` close the overlay, and the closing event reaches nothing else.
- `Ctrl+Q` does nothing while an overlay is up, and a click on the bar behind it reaches nothing.
- `OpenFile` reads and parses the file before mutating the session: with a valid file it applies the
  diagram atomically via `Command::Batch([Clear, Import])`, clearing selection and any active
  sub-mode, resetting the scroll origin to `(0, 0)` (and centering on the footprint if a non-empty
  diagram falls completely outside `[0..w, 0..h)`), and recording one `Affected::Whole` step that
  `Undo` restores and `Redo` re-applies; on any failure the active session is untouched and
  `ShowError` opens the error dialog.
- A `CommandError` returned from `Session::try_perform` leaves the active session, selection, and
  history untouched and opens the message dialog via `ShowError`.
- `SaveFile` serializes the current diagram and writes it to disk; on success the current session,
  selection, and history remain untouched; on any failure the current session is untouched and
  `ShowError` opens the error dialog.
- `ExportTextFile` renders the current diagram over its footprint to plain text and writes it to
  disk; on success the current session, selection, and history remain untouched; on any failure the
  current session is untouched and `ShowError` opens the error dialog.
- `Edit > Copy as Markdown`, `Ctrl+Shift+M`, and `Alt+M` carry out `CopyMarkdown` across states
  without colliding with `Alt+F`/`Alt+E`/`Alt+V`/`Alt+H` menu mnemonics: on an empty diagram they
  return silently without touching the clipboard sink; on a non-empty diagram they wrap the
  footprint text in fenced Markdown (escaping runs of `k >= 3` backticks with `k + 1` backticks),
  deliver it through `AppGlobal`'s injectable `ClipboardSink` (updating `global_clipboard()` and
  emitting OSC-52 in production), stay silent on success while leaving the session, selection, and
  history untouched, and open `MsgDialogState` via `ShowError` on any rendering, clipboard, or
  OSC-52 failure.
- `File > New from AI` opens `AiPromptState` in `Replace` mode; `Edit > Modify with AI` is disabled
  when `shape_count() == 0` and opens `Modify` mode when shapes exist; `Ctrl+J` (`Reach::Unclaimed`)
  opens `Modify` when shapes exist or `Replace` when empty.
- In `AiPromptState`, prompts are capped at 1,000 characters, empty submits are refused inline,
  profiles cycle `luna-medium`/`luna-low`/`mini-low`, `Ctrl+Enter`/`Ctrl+S` submit, and the 2-line
  footer wraps hints and error messages via `Wrap { trim: true }`.
- While an AI request is in flight, the modal blocks edits, resubmits, menus, and diagram mutations
  while `Ctrl+Shift+Q` still quits immediately; pressing `Esc` or clicking `Cancel` closes the modal
  and clears `active_ai_request_id` (`Action::CancelAi`) so any late `AppEvent::Ai` with a stale
  `request_id` is silently ignored; worker panics caught by `catch_unwind` and thread-spawn errors
  surface cleanly without deadlocking `in_flight`.
- Core-aligned AI validation strips `null` fields, normalizes `next_id`, detects duplicate shape ids
  on raw JSON, calls `monospace_description::parse` first, then validates typed
  `(&Diagram, &GlyphCatalog)` diagnostics (dynamic `GlyphCatalog` stroke and symbol checks,
  `Text::width()`/`Text::height()` box/label checks, allowing alphanumeric `fill` and negative `i16`
  coordinates, broken/connector-to-connector references, and `<= 65_535` footprint span per axis),
  performs at most one automatic repair round (`<= 20,000` / `<= 2,000` characters) without
  `occupied`, ignores server `telemetry`/`effort` fields, and preserves real transport error details
  on `TransportError::Unreachable`.
- A matching successful AI outcome closes `AiPromptState`, applies atomically in one Undo step via
  `Command::Batch([Clear, Import])` (opening `MsgDialogState` via `ShowError` on defensive
  `PerformResult::Invalid`), and calls `center_on_footprint()` only on `Replace` (`Modify` preserves
  `origin`); a matching failure unlocks flight and keeps the modal open preserving prompt and
  profile with the error shown inline in the wrapped footer (no toast).
- The palette is the dark BASE16 theme, read once.
- The way out is reached by the shortcut and by the menu's entry.
- A click on the entry and its shortcut apply the same action.
- `Ctrl+Shift+Q` ends the application whatever the state is, with the drop-down open and with the
  dialog up: the promise belongs to the reach, not to the key that happens to hold it.
- A key reaches the session only as an action.
- A handler that took no interest (`Ignored`) leaves the event to the next one, and the first answer
  that is not `Ignored` ends the asking.
- A handler that consumed an event stops the chain even where it changed nothing, so a press the
  drop-down trapped does not reach the diagram behind it.
- A click is answered from the drawing of the last frame.
- A left click inside the region selects the shape that owns the cell, and a click on a cell nobody
  owns drops the selection.
- A press outside the interior, and a press of any button but the left, is nobody's.
- The selected shape's cells are inverted and no others, and a selection the drawing does not record
  inverts nothing.
- Every member of a multi-selection is inverted, and no member is singled out by underline or color.
- A plain click replaces the selection with the figure that owns the cell, or clears it on a cell
  nobody owns; `Ctrl` plus a click toggles a figure in or out, leaves an unowned cell alone, and
  clears the selection when the last member leaves.
- A press without `Ctrl` is a plain click whatever other modifiers it carries.
- With more than one member the command row is
  `SELECT: [Tab] Next [Shift+Tab] Prev · [Esc] Deselect`, the status row is
  `MULTI SELECTION · <n> shapes`, `Tab` and `Shift+Tab` replace the set from the ends of drawing
  order, and every single-figure editing key is ignored rather than offered.
- `Esc` clears a multi-selection and records no step, and a sub-mode cannot be entered while one
  exists.
- A command that removes one member drops that member and leaves the rest; a walk collapses the
  selection to the figure the step touched.
- Creating or duplicating a figure leaves only the new figure selected.
- The selection survives a resize, because it is an identity rather than the cells it covered.
- A click changes no diagram: it is not a command and it records no step.
- `Delete` and `Backspace` both remove the selected figure in base selection states, record one
  step, and leave the state holding no selection: the figure the selection named is gone.
- A command that removes a figure the selection does not name leaves the selection where it was.
- The contextual status bar offers `[Del] Delete` (immediately after `[Ctrl+D] Duplicate` and before
  `[Tab] Next [Shift+Tab] Prev · [Esc] Deselect`) while a figure is selected (`SELECTED_BOX`,
  `SELECTED_LINE`, `SELECTED_CONNECTOR`), and both `Delete` and `Backspace` are answered by the
  region widget.
- `Delete` and `Backspace` with nothing selected or while in an ephemeral sub-mode perform no
  deletion.
- `Delete` is not an entry in the Edit menu and not a global unclaimed shortcut.
- A frame after a removal draws what hung from the removed figure where it stood.
- An arrow moves the selected figure one cell along its own axis, records one step, and leaves the
  selection on it.
- An arrow with nothing selected ignores the key and performs no command.
- An arrow while the bar holds the keyboard, or while an overlay is up, moves nothing.
- A move with a modifier, a release and a repeat move nothing.
- A carried-out move leaves the keyboard on the region.
- Moving, resizing, rotating, duplicating, creating (`b`/`l`/`c`), or moving a connector endpoint
  past a viewport edge auto-follows `origin` by the minimal delta so the affected shape or endpoint
  stays visible, while leaving `origin` unchanged when already visible.
- `Shift` with an arrow resizes the selected box one cell along the arrow's axis, or a selected line
  one cell along its orientation, records one step, and leaves the selection on it.
- An unmodified `r` while a line is selected toggles its orientation between horizontal and
  vertical, records one step, and leaves the selection on it; pressing `r` when not a line or in a
  sub-mode performs no command.
- A command that changes nothing records no step: a resize at the smallest size, a figure brought
  forward or to the front at the front, a figure moved backward or to the back at the back, and a
  command naming a figure the drawing does not hold all leave the history where it was, what was
  ahead of the position included.
- `Shift` with an arrow with nothing selected performs no command and leaves the key unhandled.
- `Shift` with an arrow across a selected line's orientation, or with a connector selected, performs
  no command and leaves the key unhandled.
- `Shift` with an arrow while the bar holds the keyboard, or while an overlay is up, resizes
  nothing.
- A resize with any modifier other than `Shift`, a release and a repeat resize nothing.
- The command row offers `RESIZE: Shift+↑↓←→` beside `MOVE` and `TEXT: [Enter] Edit` beside `STROKE`
  for a box, `INVERT: [x]` for a connector, and `ORDER: [z]` for every selected figure while no
  sub-mode is active; a line, a connector, the idle state without selection, and the stroke
  selection sub-mode do not offer text editing.
- Pressing `Enter` while a box is selected opens the text editor overlay; bare `t` remains ignored
  on a selected box.
- Pressing `x` while a connector is selected swaps its `from` and `to` terminals via
  `Command::InvertTerminals` and records one step unless both terminals are identical; bare `i` is
  ignored.
- The text editor is drawn over the region, leaves the status bar byte-identical to the preceding
  frame, and shows the terminal cursor only when the text buffer holds focus.
- `Ok`, `Ctrl+Enter`, and `Ctrl+S` in the text editor save via `Command::SetText`, while `Esc` and
  `Cancel` discard edits without recording a step; saving identical text records no step in history.
- While the text editor overlay is up, buffer shortcuts (`Ctrl+C`, `Ctrl+X`, `Ctrl+V`, `Ctrl+A`)
  belong to the text editor, `Ctrl+Enter` and `Ctrl+S` confirm and close the editor, while other
  application shortcuts (`Ctrl+Q`, `Ctrl+O`, `Ctrl+N`) do nothing; `Ctrl+Shift+Q` terminates the
  application even while the editor is up.
- The view opens at `(0, 0)`, and a drawing inside the first screen has collapsed scrollbars.
- The scroll origin moves freely anywhere within the `i16` plane (including negative coordinates and
  saturating at `i16` limits); removing shapes keeps `origin` where the user left it, each frame
  renders the diagram once through `FootprintSink`, and each scrollbar range covers
  `footprint ∪ first_screen((0, 0), window) ∪ current_viewport(origin, window)`.
- `DiagramState::scrolled` updates only the axis belonging to the received `ScrollOutcome` (vertical
  updates only `origin.y`; horizontal updates only `origin.x`), and `hscroll`/`vscroll` stay
  synchronized whenever `origin` changes via pan, center, auto-follow, or reset.
- The `View` menu (`Alt+V`, between `Edit` and `Help`) offers `Center View` (`Ctrl+F`) and
  `Pan Up`/`Pan Down`/`Pan Left`/`Pan Right` (`Alt+↑`/`Alt+↓`/`Alt+←`/`Alt+→`: 1 row vertical, 2
  columns horizontal). All five are `Reach::Unclaimed` global shortcuts that work across `IDLE`,
  selection, multi-selection, and sub-modes without changing selection, sub-mode, or undo history,
  are blocked when any modal overlay is open, guard a `0×0` viewport on centering, and leave bare
  `f` free for `#306` (Fill).
- The wheel moves the view by a tenth of the window, at least one cell, and `Alt` moves it across; a
  turn the content refuses changes nothing and owes no frame.
- A bar sits on the region's border, takes no cell from the window, keeps the block's corners, and
  shows only where the content does not fit.
- A press on a bar takes the view to the position it names and a drag follows the pointer; a press
  where the view already stands owes no frame.
- A scroll records no step and keeps the selection, and neither an undo nor a redo restores a view.
- A click after a scroll selects the cell under the pointer, and a press on a bar is the bar's while
  it still gives the region the keyboard.
- A drawing larger than the window gains a bar on each axis without losing a cell of the window it
  had.
- `Ctrl+Z` gives the step behind back and `Ctrl+Shift+Z` (or its alias `Ctrl+Y`) gives the step
  ahead back, each with no other modifier; both stop at the ends of the history, where a press still
  changes nothing and owes a frame.
- `Edit > Undo` and `Edit > Redo` keep their text and positions at every position of the history,
  while their enabled/disabled styling (`Modifier::DIM` across disabled rows, `Modifier::REVERSED`
  only on the selected enabled entry), initial selection (first enabled entry or `None`), and
  `Up`/`Down`/`Home`/`End`/`Enter`/click/navigation-key behavior follow `can_undo` and `can_redo`
  (disabled entries cannot be selected or activated and keep the drop-down open).
- Undo and redo select the figure their step touched
  ([#299](https://github.com/andresmoschini/monospace/issues/299)), replacing whatever was selected
  and not restoring what was selected when the command was performed.
- A walk whose figure the resulting drawing does not hold selects nothing: undo of a creation and
  redo of a removal both leave `IDLE`
  ([#299](https://github.com/andresmoschini/monospace/issues/299)).
- Walking a whole-diagram step (`Affected::Whole`, #478) clears the selection, drops any active
  sub-mode, and preserves the view; a walk at a history boundary leaves selection and sub-mode
  alone.
- Pressing `s` while a box, line, or connector is selected transitions `DiagramState` to
  `SubMode::StrokeSelect` and requests a repaint.
- In `StrokeSelect`, keys `1..=5` set the corresponding stroke, reset `sub_mode = None`, and return
  to selection; setting the same stroke produces no change and records no step in history (#285).
- In `StrokeSelect`, pressing `Esc` cancels the sub-mode (`sub_mode = None`) and returns to
  selection without altering the stroke.
- In `StrokeSelect`, every key the region is asked about that the table does not offer (arrows,
  Shift+arrows, letters, Delete, Tab, Enter, Home, End, function keys, other digits) is ignored
  (`Reply::Ignored`) and falls through; the chrome's keys are asked before the region.
- In `StrokeSelect`, a key the unclaimed global shortcut table answers (`Ctrl+Z`, `Ctrl+Shift+Z`,
  `Ctrl+Y`, `Ctrl+S`, `Ctrl+Q`, `Ctrl+N`, `Ctrl+O`, `Ctrl+F`, `Alt+↑`, `Alt+↓`, `Alt+←`, `Alt+→`) is
  ignored by the region (`Reply::Ignored`) and falls through to the global handler; `Ctrl+Shift+Q`
  is answered before the region.
- A history walk ends an active sub-mode, even when the figure it selects is the one that was
  already selected ([#299](https://github.com/andresmoschini/monospace/issues/299)).
- Losing or changing the selection (clicking another figure or outside, or removing the selected
  figure) cancels an active sub-mode (`sub_mode = None`); transferring focus to the menu bar or
  opening an application dialog keeps the sub-mode while the figure remains selected.
- The status row reports `STROKE SELECTION for <Kind> #<id> · Current: <stroke>` while the stroke
  sub-mode is active, and the command row offers the five strokes and `[Esc] Cancel`.
- Pressing `z` while a box, line, or connector is selected transitions `DiagramState` to
  `SubMode::OrderMode` and requests a repaint.
- In `OrderMode`, `PageUp` dispatches `Command::Forward`, `PageDown` `Command::Backward`, `Home`
  `Command::ToFront` and `End` `Command::ToBack`, each naming the selected figure; the sub-mode
  remains active after each.
- Each order key records one step when the figure moves; at the front, `PageUp` and `Home` record
  none, and at the back, `PageDown` and `End` record none (#285).
- In `OrderMode`, pressing `Esc` leaves the sub-mode (`sub_mode = None`) and keeps the selection.
- In `OrderMode`, every key the table does not offer (arrows, Shift+arrows, `Delete`, `Tab`,
  `Enter`, `s`, `z`, digits, function keys) is ignored (`Reply::Ignored`) and falls through.
- The status row reports
  `LAYER ORDER for <Kind> #<id> · Position: <k> of <N> · Behind: <k-1>, Ahead: <N-k>` while the
  order sub-mode is active, and the command row offers
  `ORDER: [Home] Front [End] Back [PgUp] Forward [PgDn] Backward · [Esc] Done`.
- A click on another figure or outside, removing the selected figure, and an effective undo or redo
  end `OrderMode`; moving focus to the menu bar or opening an application dialog keeps it while the
  figure remains selected.
- Pressing `1` (`End::From`) or `2` (`End::To`) while a connector is selected transitions
  `DiagramState` to `SubMode::Endpoint(End)` and requests a repaint without recording history steps.
- In `ENDPOINT_EDIT`, pressing `2` while inspecting `End::From` switches to `End::To`, and pressing
  `1` while inspecting `End::To` switches to `End::From`; pressing the active endpoint's own key is
  ignored.
- In `ENDPOINT_EDIT`, pressing `Esc` leaves the sub-mode (`sub_mode = None`), keeps the connector
  selected, and records zero history steps.
- In `ENDPOINT_EDIT`, row 0 formats the active endpoint across three blocks:
  `ENDPOINT <n>. <From|To> of Connector #<id> · <Kind> #<target_id> [<Anchor> (<dx>, <dy>) out:<out>] · Term: <terminal>`
  for attached endpoints, and
  `ENDPOINT <n>. <From|To> of Connector #<id> · Detached (<x>, <y>) [<Leaving>] · Term: <terminal>`
  for detached endpoints.
- In `ENDPOINT_EDIT`, row 1 offers uncategorized `[0] Detach` and `ATTACH: [a]` (on attached
  endpoints, after `OUT: [+] [-]` / `[r] Reset`) or `LEAVING: [d]` and `ATTACH: [a]` (on detached
  endpoints, after `MOVE: ↑↓←→`), with `[a]` offered whenever at least one attachable shape exists,
  before `TERMINAL: [t]` and the endpoint switch key (`[2] To` or `[1] From`).
- In `ENDPOINT_EDIT` on an attached endpoint, pressing `0` dispatches `Command::DetachEndpoint`,
  freezing the endpoint at its resolved canvas coordinates with `reference.anchor.leaving()`, and
  transitions the status bar to the detached layout while remaining in `SubMode::Endpoint(end)`.
- Pressing `d` while in `ENDPOINT_EDIT` on a detached endpoint transitions `DiagramState` to
  `SubMode::LeavingSelect(End)` and requests a repaint without recording history steps.
- In `LeavingSelect(end)`, row 0 formats
  `LEAVING for <n>. <From|To> of Connector #<id> · Detached (<x>, <y>) · Current: <leaving>`.
- In `LeavingSelect(end)`, row 1 offers
  `LEAVING: [1] ↑ North [2] → East [3] ↓ South [4] ← West · [Esc] Cancel`.
- In `LeavingSelect(end)`, keys `1..=4` dispatch `Command::SetEndpointLeaving`, transition back to
  `SubMode::Endpoint(end)`, and request a repaint. Selecting the leaving direction the endpoint
  already carries produces no change and records no step in history (#285).
- In `LeavingSelect(end)`, pressing `Esc` cancels the selection, transitions back to
  `SubMode::Endpoint(end)`, and requests a repaint without altering the leaving direction or
  recording history steps.
- In `LeavingSelect(end)`, every key the table does not offer (arrows, letters, other digits,
  function keys) is ignored (`Reply::Ignored`) and falls through to unclaimed universal shortcuts.
- A click on another figure or outside, removing the selected connector, and an effective undo or
  redo end `LeavingSelect(End)`; moving focus to the menu bar or opening an application dialog keeps
  it while the connector remains selected.
- Pressing `a` while in `ENDPOINT_EDIT` on either a detached or an already-attached endpoint (when
  at least one attachable shape exists) transitions `DiagramState` to
  `SubMode::AttachSelect { end, target }` with `target` focusing the first candidate shape in
  drawing order and requests a repaint without recording history steps; confirming on an already-
  attached endpoint re-hangs it in one reversible `Command::Hang` step.
- In `AttachSelect { end, target }`, row 0 formats
  `ATTACH for <n>. <From|To> of Connector #<id> · <endpoint_at> · Target: <Box|Line> #<target> · <i> of <count>`.
- In `AttachSelect { end, target }`, row 1 offers
  `TARGET: [Tab] Next [Shift+Tab] Prev · ANCHOR: [1] Top [2] Right [3] Bottom [4] Left · [Esc] Cancel`.
- In `AttachSelect { end, target }`, `Tab` advances candidate target focus to the next box or line
  in drawing order (wrapping to first); `Shift+Tab` retreats to the previous candidate; a mouse
  click on an attachable canvas shape focuses it as `target` without confirming the attachment.
- In `AttachSelect { end, target }`, keys `1..=4` dispatch `Command::Hang`, attach the endpoint to
  the chosen anchor face with zero offset and standoff, transition back to `SubMode::Endpoint(end)`,
  and request a repaint. If the endpoint already hangs from the same target and anchor with zero
  offset and standoff, the target is absent or is a connector, or the target produces no change,
  zero steps are recorded (#285).
- In `AttachSelect { end, target }`, pressing `Esc` cancels the selection, transitions back to
  `SubMode::Endpoint(end)`, and requests a repaint without altering the attachment or recording
  history steps.
- In `AttachSelect { end, target }`, every key the table does not offer (arrows, letters, other
  digits, function keys) is ignored (`Reply::Ignored`) and falls through to unclaimed universal
  shortcuts.
- A click outside attachable shapes or on the selected connector, removing the selected connector,
  and an effective undo or redo end `AttachSelect`; moving focus to the menu bar or opening an
  application dialog keeps it while the connector remains selected.
- Pressing `t` while in `ENDPOINT_EDIT` transitions `DiagramState` to `SubMode::TerminalSelect(End)`
  and requests a repaint without recording history steps.
- In `TerminalSelect(end)`, row 0 formats
  `TERMINAL for <n>. <From|To> of Connector #<id> · Current: <terminal>` where `<terminal>`
  dynamically orients directional symbols against the endpoint's leaving direction.
- In `TerminalSelect(end)`, row 1 offers
  `TERMINAL: [1] Arm ─ [2] Solid ▶ [3] Outline ▷ [4] Arrow → [5] Ptr ► [6] SmSol ▸ [7] SmOut ▹ [8] ASCII > [9] Glyph · [Esc] Cancel`.
- In `TerminalSelect(end)`, keys `1..=8` dispatch `Command::SetEndpointTerminal`, transition back to
  `SubMode::Endpoint(end)`, and request a repaint. Selecting the terminal the endpoint already
  carries produces no change and records no step in history (#285).
- In `TerminalSelect(end)`, pressing `9` opens the `GlyphDialogState` overlay (seeded and
  pre-selected via `select_all()` when the active endpoint already carries a custom glyph) while
  retaining `SubMode::TerminalSelect(end)`. Confirming empty or invalid input keeps the dialog open
  with an inline validation error that clears on edit and returns focus to the input with cursor at
  the end; confirming a valid single glyph closes the dialog, applies `Command::SetEndpointTerminal`
  via `Action::SetEndpointGlyph` (reporting any defensive `PerformResult::Invalid` via
  `MsgDialogState`), and transitions back to `SubMode::Endpoint(end)`; `Esc` and `Cancel` close the
  dialog without mutating the session, while `Ctrl+Shift+Q` still forces exit.
- In `TerminalSelect(end)`, pressing `Esc` cancels the selection, transitions back to
  `SubMode::Endpoint(end)`, and requests a repaint without altering the terminal or recording
  history steps.
- In `TerminalSelect(end)`, every key the table does not offer (arrows, letters, other digits,
  function keys) is ignored (`Reply::Ignored`) and falls through to unclaimed universal shortcuts.
- A click on another figure or outside, removing the selected connector, and an effective undo or
  redo end `TerminalSelect(End)`; moving focus to the menu bar or opening an application dialog
  keeps it while the connector remains selected.
- A click on another figure or outside, removing the selected connector, and an effective undo or
  redo end `ENDPOINT_EDIT`; moving focus to the menu bar or opening an application dialog keeps it
  while the connector remains selected.
- The contextual command row and the widget dispatcher derive offered and accepted keys from a
  unified context table (Option D), guaranteeing offer equals acceptance.
- `Tab` in `IDLE` on a diagram with shapes selects the first figure in drawing order and repaints;
  `Shift+Tab` (`BackTab`) selects the last figure in drawing order and repaints.
- `Tab` in `IDLE` on an empty diagram is ignored (`Reply::Ignored`), and the command row displays
  `CREATE: [b] Box [l] Line [c] Connector` without `SELECT`.
- `Tab` while a figure is selected advances selection to the next figure in drawing order (wrapping
  to first); `Shift+Tab` retreats to the previous figure (wrapping to last).
- On a single-figure diagram, pressing `Tab` or `Shift+Tab` while the shape is selected consumes the
  key (`Reply::Consumed`) without repainting or changing selection.
- In all inline sub-modes (`StrokeSelect`, `OrderMode`, `Endpoint`, `TerminalSelect`,
  `LeavingSelect`), `Tab` and `Shift+Tab` are ignored (`Reply::Ignored`) and leave the sub-mode
  intact (in `AttachSelect`, they cycle target candidate focus instead).
- The contextual bar in `IDLE` offers
  `CREATE: [b] Box [l] Line [c] Connector · SELECT: [Tab] Next [Shift+Tab] Prev [Click] Pick` when
  shapes exist, and `CREATE: [b] Box [l] Line [c] Connector` when the diagram has 0 shapes.
- In `IDLE`, pressing `b`, `l`, or `c` creates a default box, line, or connector at the viewport
  center, records one step in the session, and selects the new shape; pressing them while a shape is
  selected is ignored.
- Base selection states (`SELECTED_BOX`, `SELECTED_LINE`, `SELECTED_CONNECTOR`) offer
  `... · [Ctrl+D] Duplicate · [Del] Delete · [Tab] Next [Shift+Tab] Prev · [Esc] Deselect`.
- An open drop-down does not keep either key.
- The contextual status bar offers `[Ctrl+D] Duplicate` immediately before
  `[Del] Delete · [Tab] Next [Shift+Tab] Prev · [Esc] Deselect` while a figure is selected
  (`SELECTED_BOX`, `SELECTED_LINE`, `SELECTED_CONNECTOR`), and pressing `Ctrl+D` dispatches
  `Action::Duplicate`.
- Pressing `Ctrl+D` while a box, line, or detached connector is selected clones the shape displaced
  by `Delta { dx: 2, dy: 1 }` via `Shape::displaced_by` (saturating safely at `i16` bounds), adds it
  via `Session::add` (`Command::Add`) at the front of the drawing order with a new `ShapeId`,
  records one step in history, and immediately selects the duplicate.
- Duplicating a box or line preserves its styling and content while leaving existing connectors
  attached to the original shape; duplicating a connector with at least one `Reference` endpoint is
  rejected without mutating the session or history and opens `MsgDialogState` via
  `Action::ShowError`.
- `Ctrl+D` with nothing selected (`IDLE`) or while in an ephemeral sub-mode performs no duplication
  and is ignored; bare `d` is ignored in base selection states.
- A frame after an undo draws the restored diagram.
- The application keeps no history and reads no position: its whole use of the steps is the two
  walks.
- The error handler does not answer with the error again.

## 8. Open questions

- **The shortcut table and the menu.** Two places that can disagree, and the question is where they
  are joined: a table of shortcuts that the menu reads would be one place, and a menu that reads a
  table of actions would be another. Contextual actions (such as `Delete`) are removed from the
  global menu and managed by the unified context table (Option D), leaving only universal actions
  (`Undo`, `Redo`, `Copy as Markdown`, `Modify with AI`) in the Edit menu.
- **What the status bar says.** The contextual two-row bar format and its idle and selection content
  are settled by [#279](https://github.com/andresmoschini/monospace/issues/279). The non-binding
  design direction and three-stage roadmap for the remaining contextual states and connector editing
  live in [`contextual-ui.md`](contextual-ui.md) and [`connector-editing.md`](connector-editing.md).
  Multi-line wrapping without truncation and dynamic bar height are tracked in
  [#280](https://github.com/andresmoschini/monospace/issues/280). What the bar says about the state
  of the session — the current file name and unsaved-changes state — is the editing surface's, and
  [#380](https://github.com/andresmoschini/monospace/issues/380) tracks it.
- **The light terminal.** The framework has light palettes and a light theme, and the light theme is
  the dark one over a light palette, so "looks right on a light terminal" is a palette to choose
  rather than a style set that exists.
