//! The drawing the last frame produced, and the session it was drawn from.
//!
//! **The session is read on every frame and changed only by an action.** Every frame draws it into
//! the window the interior gives; the region's contextual actions change it, all carried out in
//! `crate::callbacks`: **Delete** performs one removal, **Move** and **Resize** displace and
//! resize the selected figure, **`SetStroke`** gives it another stroke, and the Edit menu's **Undo**
//! and **Redo** walk the history those commands recorded. The application keeps no history of its
//! own: the session is the history.
//!
//! **The selection follows the diagram.** A selection names a figure the session holds, or nothing
//! is selected: [`DiagramState::perform`] reconciles the two after every command, so a command that
//! takes the selected figure away drops the identity without having to name the selection.
//!
//! **Free `i16` camera:** the scroll origin moves freely anywhere in the `i16` plane, and each
//! axis's scrollbar offset is derived from `footprint ∪ first_screen ∪ current_viewport`, so a
//! content change that moves the drawing's first cell does not carry the view with it while
//! scrollbars still collapse when content and viewport fit the first screen.

use monospace_core::{
    Buffer, Cell, CellReader, Direction, Footprint, FootprintSink, GlyphCatalog, Offset,
    Orientation, OwnerReader, Pos, ShapeId, Size, StampMode, StampSink, Stroke, SymbolStyleName,
    Terminal, Window,
};
use monospace_diagram::{Delta, Endpoint, EndpointAt, Shape};
use monospace_editing::{Affected, Command, CommandError, PerformOutcome, Session};
use rat_widget::event::ScrollOutcome;
use rat_widget::scrolled::{ScrollAreaState, ScrollState};
use ratatui_core::layout::{Position, Rect};

use crate::camera;
use crate::chrome::Target;
use crate::vocabulary::Reply;

/// The drawing the last frame produced, and the session it was drawn from.
pub(crate) struct DiagramState {
    /// The scroll origin: the position in the plane the interior's top-left corner reaches.
    ///
    /// **Free `i16` camera**: starts at `(0, 0)` and moves freely anywhere within `i16` bounds via
    /// keyboard panning (`Alt+Arrows`), centering (`Ctrl+F`), auto-follow, mouse wheel, or
    /// scrollbar drags. Each axis's scrollbar offset is derived from the origin, footprint, and
    /// first screen rather than kept beside it.
    origin: Pos,

    /// The window the last frame drew into, kept so that a click is answered from the picture
    /// the person saw rather than from a drawing made when the click arrives (D4). Empty until
    /// the first frame is drawn.
    buffer: Buffer,

    /// The footprint the last frame's drawing left, measured on its way into `buffer`.
    ///
    /// **Measured while the stamps pass rather than asked of the cells afterwards**: a stamp the
    /// window discarded and a stamp the composition found already decided both count, and the
    /// buffer cannot answer for either. `None` until the first frame is drawn.
    footprint: Option<Footprint>,

    /// The vertical bar's own state: where its thumb stands, and how far the content lets it travel.
    ///
    /// **Kept beside the origin and derived from it** (D1): `redraw` writes the page, the reach and
    /// the offset of every frame, so a content change moves the thumb with the drawing rather than
    /// leaving it where the frame before it stood. The state is the helper's because the bar that
    /// draws it and the press it answers are the helper's too.
    vscroll: ScrollState,

    /// The horizontal bar's own state, derived from the origin as [`Self::vscroll`] is.
    hscroll: ScrollState,

    /// The interior the last frame drew the diagram into, as the screen holds it. A click arrives
    /// as a column and a row of the screen, and this is what says whether it landed inside the
    /// window and what its offset from the window's corner is. Empty until the first frame is
    /// drawn, and empty for a screen too short to hold a region.
    interior: Rect,

    /// The region's own rectangle, border included, as the last frame drew it. **A press on the
    /// border is the region's without being the window's** (rule 2 of #189), so the outer
    /// rectangle is kept beside the interior rather than derived from it.
    region: Rect,

    /// The identities of the selected figures, in drawing order, and empty while nothing is
    /// selected.
    ///
    /// **A set of members and not one identity** (D1 of #378): `Ctrl` plus a click toggles a figure
    /// in and out, so a selection may hold several. There is no primary member and no cursor: with
    /// the keyboard gesture deferred, nothing names or traverses one.
    ///
    /// **An identity rather than the cells it inverted** (D2): what is inverted is recomputed from
    /// the drawing of each frame, so a resize gives the window another size and the selection
    /// follows the shape rather than a rectangle left where it was. A walk over the history selects
    /// the figure the step touched (#299).
    ///
    /// **Every member is a figure the diagram holds**: `perform` reconciles the set with the
    /// diagram after every command, so one that takes a figure away drops that member without
    /// naming the selection.
    selected: Vec<ShapeId>,

    /// The active sub-mode, or `None` if in normal mode.
    sub_mode: Option<SubMode>,

    /// **The session is read on every frame and changed by the region's actions and the menu's two
    /// walks**: Delete performs its one command, Move, Resize and `SetStroke` change the selected
    /// figure, Undo and Redo give a step back, and every other slice reads it.
    session: Session,

    /// Count of `Diagram::draw` traversals issued by this state, used in tests to verify that
    /// [`Self::redraw`] renders the diagram once per frame.
    #[cfg(test)]
    draw_calls: std::cell::Cell<usize>,
}

pub(crate) use monospace_diagram::End;

/// The displacement applied to a duplicated shape so it sits visibly apart from the original.
const DUPLICATE_OFFSET: Delta = Delta { dx: 2, dy: 1 };

/// The outcome of performing a command on a [`DiagramState`].
///
/// Mirrors [`PerformOutcome`] without cloning the updated [`Session`] back to the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PerformResult {
    /// The command changed the diagram and recorded one step.
    Applied,
    /// The command was applicable to the diagram but changed nothing.
    Noop,
    /// The command violated a precondition of the diagram it was given.
    Invalid(CommandError),
}

/// The outcome of duplicating the currently selected figure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DuplicateOutcome {
    /// The shape was displaced by `(+2, +1)`, added to the session at the front, and selected.
    Duplicated(ShapeId),
    /// Nothing (or a multi-selection) was selected, so nothing changed.
    NoSelection,
    /// The selected connector has at least one attached (`Reference`) endpoint and cannot be
    /// duplicated.
    AttachedConnector,
}

/// An inline sub-mode of the diagram region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SubMode {
    /// Choosing a stroke for the selected figure.
    StrokeSelect,
    /// Moving the selected figure through the layer order.
    OrderMode,
    /// Inspecting and editing a single connector endpoint.
    Endpoint(End),
    /// Choosing a terminal style for the active connector endpoint.
    TerminalSelect(End),
    /// Choosing a leaving direction for the active detached connector endpoint.
    LeavingSelect(End),
    /// Choosing a target shape and an attachment point for the active detached endpoint.
    AttachSelect { end: End, target: ShapeId },
}

impl SubMode {
    /// The parent sub-mode to return to when leaving this sub-mode, or `None` if leaving returns to
    /// normal selection.
    #[must_use]
    pub(crate) fn parent(self) -> Option<Self> {
        match self {
            Self::TerminalSelect(end)
            | Self::LeavingSelect(end)
            | Self::AttachSelect { end, .. } => Some(Self::Endpoint(end)),
            Self::StrokeSelect | Self::OrderMode | Self::Endpoint(_) => None,
        }
    }
}

impl DiagramState {
    /// A state over `session` that has not drawn a frame yet.
    #[must_use]
    pub(crate) fn new(session: Session) -> Self {
        let origin = Pos { x: 0, y: 0 };

        Self {
            origin,
            buffer: Buffer::new(Window {
                origin,
                size: Size {
                    width: 0,
                    height: 0,
                },
            }),
            footprint: None,
            vscroll: ScrollState::new(),
            hscroll: ScrollState::new(),
            interior: Rect::new(0, 0, 0, 0),
            region: Rect::new(0, 0, 0, 0),
            selected: Vec::new(),
            sub_mode: None,
            session,
            #[cfg(test)]
            draw_calls: std::cell::Cell::new(0),
        }
    }

    /// The session this diagram state holds.
    pub(crate) fn session(&self) -> &Session {
        &self.session
    }

    /// The glyph the last drawing put at `at`, or `None` where it put none: a position outside the
    /// window, a cell no shape wrote, or a cell this catalog does not answer.
    ///
    /// **The click's offset is the window's to translate**: `CellReader::cell` takes a position,
    /// and the window turns the column and the row the terminal reports into one.
    pub(crate) fn glyph<'a>(&'a self, at: Offset, catalog: &'a GlyphCatalog) -> Option<&'a str> {
        self.buffer
            .window()
            .position(at)
            .and_then(|position| self.buffer.cell(position))
            .and_then(|cell| cell.glyph_str(catalog))
    }

    /// The footprint the last frame's drawing reaches, or `None` before the first [`redraw`].
    ///
    /// **The drawing's and not the window's**: the sink measures every stamp before the buffer
    /// consults its window, so a diagram larger than the interior reaches past it and one drawn at
    /// a scroll origin away from `(0, 0)` is measured where it stands. `min` is the top-left corner
    /// in the plane, which is what bounds the origin; the click paths above stay in offsets and are
    /// unaffected.
    ///
    /// **The last frame's, measured when that frame was drawn**: it is re-measured by [`redraw`],
    /// and it changes when the session does rather than when the screen does. Its reader is the
    /// status bar, which is why it is read once the region is drawn and not while the state is
    /// built.
    ///
    /// [`redraw`]: Self::redraw
    pub(crate) fn footprint(&self) -> Option<Footprint> {
        self.footprint
    }

    /// The scroll origin the last frame drew at.
    ///
    /// **The status line reads it on every frame** to report the viewport position in the idle
    /// context, and the tests verify where scrolling or panning moves it.
    pub(crate) fn origin(&self) -> Pos {
        self.origin
    }

    /// Moves the scroll origin by `(dx, dy)` using saturating `i16` arithmetic and synchronizes
    /// both scrollbars.
    ///
    /// Returns `true` if the origin moved, or `false` if it was already at the `i16` boundary.
    pub(crate) fn pan_by(&mut self, dx: i16, dy: i16) -> bool {
        let target = camera::pan_origin(self.origin, dx, dy);
        if target == self.origin {
            return false;
        }
        self.origin = target;
        self.sync_scrollbars();
        true
    }

    /// Centers the viewport origin over the current diagram's footprint, or resets to `(0, 0)`
    /// when the diagram has no footprint, and synchronizes both scrollbars.
    ///
    /// Guards against an empty (`0×0`) interior so calling before the first frame or in a tiny
    /// terminal leaves `origin` untouched. Returns `true` if the origin changed.
    pub(crate) fn center_on_footprint(&mut self) -> bool {
        if self.interior.is_empty() {
            return false;
        }
        let footprint = self.measure();
        let target = camera::center_origin_for_footprint(
            footprint,
            Size {
                width: self.interior.width,
                height: self.interior.height,
            },
        );
        if target == self.origin {
            return false;
        }
        self.origin = target;
        self.sync_scrollbars_with(footprint);
        true
    }

    /// Adjusts the scroll origin by the minimal delta needed to keep `bounds` visible in the
    /// current viewport and synchronizes both scrollbars, leaving `origin` unchanged when already
    /// visible or before the first non-empty frame. Returns `true` if the origin moved.
    pub(crate) fn ensure_bounds_visible(&mut self, bounds: Footprint) -> bool {
        let target = camera::ensure_bounds_visible_origin(
            self.origin,
            Size {
                width: self.interior.width,
                height: self.interior.height,
            },
            bounds,
        );
        if target == self.origin {
            return false;
        }
        self.origin = target;
        self.sync_scrollbars();
        true
    }

    /// Ensures the rendered footprint of `id` is visible in the current viewport.
    fn ensure_shape_visible(&mut self, id: ShapeId) {
        if self.interior.is_empty() {
            return;
        }
        if let Some(bounds) = self.measure_shape(id) {
            self.ensure_bounds_visible(bounds);
        }
    }

    /// Ensures the resolved position of connector endpoint `end` on `id` is visible in the current
    /// viewport, falling back to the connector's full footprint if the endpoint does not resolve.
    fn ensure_endpoint_visible(&mut self, id: ShapeId, end: End) {
        if self.interior.is_empty() {
            return;
        }
        let diagram = self.session.diagram();
        let endpoint_pos = diagram.get(id).and_then(|shape| match (shape, end) {
            (Shape::Connector { from, .. }, End::From) => from.resolve(diagram),
            (Shape::Connector { to, .. }, End::To) => to.resolve(diagram),
            _ => None,
        });
        if let Some(pos) = endpoint_pos {
            self.ensure_bounds_visible(Footprint { min: pos, max: pos });
        } else {
            self.ensure_shape_visible(id);
        }
    }

    /// Resets the scroll origin to `(0, 0)` and synchronizes both scrollbars.
    ///
    /// Called on `New` so the viewport returns to the top-left corner even when the command itself
    /// is a no-op (for instance, `New` on an already-empty panned canvas).
    pub(crate) fn reset_origin(&mut self) {
        self.origin = Pos { x: 0, y: 0 };
        self.sync_scrollbars();
    }

    /// Positions the camera after loading a diagram (`Open` or `Open Demo`).
    ///
    /// Resets `origin` to `(0, 0)` first. If the loaded diagram is non-empty and its footprint
    /// falls completely outside the viewport at `(0, 0)` (disjoint from `[0..w, 0..h)` when the
    /// interior is non-empty), centers the viewport on the footprint instead.
    pub(crate) fn position_after_open(&mut self) {
        self.origin = Pos { x: 0, y: 0 };
        let footprint = self.measure();
        if !self.interior.is_empty()
            && let Some(fp) = footprint
            && !camera::intersects_viewport(
                fp,
                self.origin,
                Size {
                    width: self.interior.width,
                    height: self.interior.height,
                },
            )
        {
            self.center_on_footprint();
            return;
        }
        self.sync_scrollbars_with(footprint);
    }

    /// The identities of the selected figures, in drawing order, and empty while nothing is
    /// selected.
    ///
    /// **The reader of a set**: a multi-selection is visible here and nowhere else. The single-
    /// figure readers below answer `None` for it, so no existing consumer acts on one member of
    /// several by accident (D1 of #378).
    pub(crate) fn selected_ids(&self) -> Vec<ShapeId> {
        self.selected.clone()
    }

    /// The selected identity when the set holds exactly one member, or `None` while nothing is
    /// selected and while several are.
    ///
    /// **The identity and not the cells it covers**: a resize, a scroll or a command that moves
    /// the shape changes what is inverted without changing this (D2).
    ///
    /// **`None` for a set of several is the guarantee** (D1 of #378): every single-figure action
    /// reads this, so a multi-selection can never act on its first member.
    pub(crate) fn selected(&self) -> Option<ShapeId> {
        match self.selected.as_slice() {
            [id] => Some(*id),
            _ => None,
        }
    }

    /// The selected identity and the shape it names, or `None` if nothing is selected, several are,
    /// or the selected id is not in the diagram.
    ///
    /// **One answer rather than two reads**: a caller that needs the identity and the shape asks
    /// once, so the two cannot name different figures.
    pub(crate) fn selected_entry(&self) -> Option<(ShapeId, &Shape)> {
        let id = self.selected()?;
        self.session.diagram().get(id).map(|shape| (id, shape))
    }

    /// The shape currently selected, or `None` if nothing is selected or the selected id is not in
    /// the diagram.
    pub(crate) fn selected_shape(&self) -> Option<&Shape> {
        self.selected_entry().map(|(_, shape)| shape)
    }

    /// The active sub-mode, or `None` if in normal mode.
    pub(crate) fn sub_mode(&self) -> Option<SubMode> {
        self.sub_mode
    }

    /// Sets the active sub-mode.
    pub(crate) fn set_sub_mode(&mut self, sub_mode: Option<SubMode>) {
        self.sub_mode = sub_mode;
    }

    /// Whether `shape` can serve as an attachment target for a connector endpoint.
    ///
    /// Connectors attach to boxes and lines.
    #[must_use]
    pub(crate) fn is_attachable(shape: &Shape) -> bool {
        matches!(shape, Shape::Box { .. } | Shape::Line { .. })
    }

    /// The identities of all attachable figures in the diagram, in drawing order.
    #[must_use]
    pub(crate) fn attach_candidates(&self) -> Vec<ShapeId> {
        self.session
            .diagram()
            .shapes()
            .filter(|(_, shape)| Self::is_attachable(shape))
            .map(|(id, _)| id)
            .collect()
    }

    /// Enters the attach target selector for the active detached connector endpoint, focusing the
    /// first attachable candidate in drawing order. Returns `true` if the sub-mode was entered.
    pub(crate) fn enter_attach_select(&mut self) -> bool {
        let Some(SubMode::Endpoint(end)) = self.sub_mode else {
            return false;
        };
        let Some(&first) = self.attach_candidates().first() else {
            return false;
        };
        self.sub_mode = Some(SubMode::AttachSelect { end, target: first });
        true
    }

    /// Focuses the next attachable candidate in drawing order, wrapping to the first. Returns
    /// `true` if the focused target changed.
    pub(crate) fn focus_next_attach_target(&mut self) -> bool {
        let Some(SubMode::AttachSelect {
            target: current, ..
        }) = self.sub_mode
        else {
            return false;
        };
        let candidates = self.attach_candidates();
        if candidates.is_empty() {
            return false;
        }
        let next = match candidates.iter().position(|&id| id == current) {
            Some(index) => candidates[(index + 1) % candidates.len()],
            None => candidates[0],
        };
        self.focus_attach_target(next)
    }

    /// Focuses the previous attachable candidate in drawing order, wrapping to the last. Returns
    /// `true` if the focused target changed.
    pub(crate) fn focus_previous_attach_target(&mut self) -> bool {
        let Some(SubMode::AttachSelect {
            target: current, ..
        }) = self.sub_mode
        else {
            return false;
        };
        let candidates = self.attach_candidates();
        if candidates.is_empty() {
            return false;
        }
        let prev = match candidates.iter().position(|&id| id == current) {
            Some(index) => candidates[(index + candidates.len() - 1) % candidates.len()],
            None => *candidates.last().unwrap_or(&candidates[0]),
        };
        self.focus_attach_target(prev)
    }

    /// Sets the focused attach target to `target` if `target` is an attachable shape and different
    /// from the currently focused target. Returns `true` if the focused target changed.
    pub(crate) fn focus_attach_target(&mut self, target: ShapeId) -> bool {
        let Some(SubMode::AttachSelect {
            end,
            target: current,
        }) = self.sub_mode
        else {
            return false;
        };
        if current == target {
            return false;
        }
        let is_attachable = self
            .session
            .diagram()
            .get(target)
            .is_some_and(Self::is_attachable);
        if !is_attachable {
            return false;
        }
        self.sub_mode = Some(SubMode::AttachSelect { end, target });
        true
    }

    /// Replaces the selection with `selection`, one member or none, and says whether the screen has
    /// to be painted again.
    ///
    /// **A plain click replaces the set**, which is why a selection of several is replaced whole
    /// rather than compared member by member (D2 of #378).
    ///
    /// **A click that selects what is already selected changed nothing**, and neither did one on a
    /// cell nobody owns with no selection to drop: the answer is `false` and the frame is not owed.
    ///
    /// **Changing or dropping the selection ends any active sub-mode**: the sub-mode belongs to the
    /// figure that was selected, so another selection or no selection starts fresh.
    pub(crate) fn select(&mut self, selection: Option<ShapeId>) -> bool {
        let members: Vec<ShapeId> = selection.into_iter().collect();
        if self.selected == members {
            return false;
        }

        self.selected = members;
        self.sub_mode = None;
        true
    }

    /// Toggles `id` in the set, keeping the members in drawing order, and says whether the screen
    /// has to be painted again.
    ///
    /// **`Ctrl` plus a click is the only caller** (D2 of #378): a figure absent from the set joins
    /// it and one already there leaves it. **Removing the last member leaves nothing selected**,
    /// and **a set that changed ends any active sub-mode**, for the reason [`Self::select`] does.
    ///
    /// **An identity the diagram does not hold changes nothing**: the invariants of the field say
    /// every member is a figure the diagram holds, and this is where a caller could break it.
    pub(crate) fn toggle_selected(&mut self, id: ShapeId) -> bool {
        if self.session.diagram().get(id).is_none() {
            return false;
        }

        let mut members = self.selected.clone();
        match members.iter().position(|&member| member == id) {
            Some(index) => {
                members.remove(index);
            }
            None => members.push(id),
        }
        members.sort_by_key(|&member| self.session.diagram().place_of(member));

        if members == self.selected {
            return false;
        }

        self.selected = members;
        self.sub_mode = None;
        true
    }

    /// Selects the next figure in drawing order (`Diagram::shapes()`, back-to-front), wrapping from
    /// the front-most figure back to the first. When nothing is selected or several figures are,
    /// selects the first (back-most) figure. Returns `true` if the selection changed.
    pub(crate) fn select_next(&mut self) -> bool {
        self.cycle_selection(true)
    }

    /// Selects the previous figure in drawing order (`Diagram::shapes()`, front-to-back), wrapping
    /// from the first (back-most) figure to the last (front-most). When nothing is selected or
    /// several figures are, selects the last (front-most) figure. Returns `true` if the selection
    /// changed.
    pub(crate) fn select_previous(&mut self) -> bool {
        self.cycle_selection(false)
    }

    /// Replaces the selection with the next (`forward`) or previous figure in drawing order.
    ///
    /// **Empty and multi-selection answer identically**: `self.selected()` yields `None` for both,
    /// so cycling from a multi-selection lands on the first (`forward`) or last figure just as it
    /// does from `IDLE`, without tracking a primary member or cursor.
    fn cycle_selection(&mut self, forward: bool) -> bool {
        let ids: Vec<ShapeId> = self.session.diagram().shapes().map(|(id, _)| id).collect();
        if ids.is_empty() {
            return false;
        }
        let target = match self
            .selected()
            .and_then(|current| ids.iter().position(|&id| id == current))
        {
            Some(index) if forward => ids[(index + 1) % ids.len()],
            Some(index) => ids[(index + ids.len() - 1) % ids.len()],
            None if forward => ids[0],
            None => ids[ids.len() - 1],
        };
        self.select(Some(target))
    }

    /// The canvas position at the center of the viewport window.
    ///
    /// Computed from the current scroll origin and half the buffer window dimensions.
    pub(crate) fn viewport_center(&self) -> Pos {
        camera::viewport_center(self.origin, self.buffer.window().size)
    }

    /// Adds `shape` to the session, selects the newly assigned identity, ensures its bounds are
    /// visible in the viewport, and returns it.
    pub(crate) fn add_shape(&mut self, shape: Shape) -> ShapeId {
        let (session, id) = self.session.add(shape);
        self.session = session;
        self.select(Some(id));
        self.ensure_shape_visible(id);
        id
    }

    /// Clones the currently selected shape displaced by `(+2, +1)` via [`Shape::displaced_by`],
    /// adds it to the session at the front of the drawing order, selects the newly assigned
    /// identity, and returns the outcome.
    ///
    /// Connectors with at least one [`EndpointAt::Reference`] endpoint are rejected with
    /// [`DuplicateOutcome::AttachedConnector`] without mutating the session.
    pub(crate) fn duplicate_selected(&mut self) -> DuplicateOutcome {
        let Some(shape) = self.selected_shape() else {
            return DuplicateOutcome::NoSelection;
        };

        if let Shape::Connector { from, to, .. } = shape
            && (matches!(from.at, EndpointAt::Reference(_))
                || matches!(to.at, EndpointAt::Reference(_)))
        {
            return DuplicateOutcome::AttachedConnector;
        }

        let displaced = shape.displaced_by(DUPLICATE_OFFSET);
        DuplicateOutcome::Duplicated(self.add_shape(displaced))
    }

    /// Creates a 5×5 box with `"light"` stroke at the viewport center and selects it.
    pub(crate) fn create_box(&mut self) -> ShapeId {
        let center = self.viewport_center();
        self.add_shape(Shape::Box {
            at: center,
            size: Size {
                width: 5,
                height: 5,
            },
            stroke: Stroke::from("light"),
            fill: None,
            text: None,
        })
    }

    /// Creates a vertical line of length 5 with `"light"` stroke at the viewport center and selects
    /// it.
    pub(crate) fn create_line(&mut self) -> ShapeId {
        let center = self.viewport_center();
        self.add_shape(Shape::Line {
            at: center,
            len: 5,
            orientation: Orientation::Vertical,
            stroke: Stroke::from("light"),
        })
    }

    /// Creates a detached connector with `"light"` stroke at the viewport center and selects it.
    pub(crate) fn create_connector(&mut self) -> ShapeId {
        let center = self.viewport_center();
        self.add_shape(Shape::Connector {
            from: Endpoint::absolute(
                center,
                Direction::Right,
                Terminal::Symbol {
                    style: SymbolStyleName::from("outline"),
                },
            ),
            to: Endpoint::absolute(
                Pos {
                    x: center.x.saturating_add(5),
                    y: center.y.saturating_add(5),
                },
                Direction::Left,
                Terminal::Symbol {
                    style: SymbolStyleName::from("solid"),
                },
            ),
            stroke: Stroke::from("light"),
        })
    }

    /// The shape the drawing of the last frame records at `at`, or `None` where nobody holds the
    /// cell.
    ///
    /// **The answer is `OwnerReader::owner`'s and its `None` is passed on whole**: the window may
    /// not hold the offset, no shape may have written the cell, or no shape may have decided it.
    ///
    /// **The window is asked first and the record second**: `OwnerReader::owner` takes a position,
    /// and the click arrives as an offset from the interior's corner, so `Window::position` is what
    /// turns one into the other. The window's origin is the scroll origin, so nothing is added to
    /// the column and the row the terminal reports.
    pub(crate) fn owner(&self, at: Offset) -> Option<ShapeId> {
        self.buffer
            .window()
            .position(at)
            .and_then(|position| self.buffer.owner(position))
    }

    /// Performs `command` on the session via [`Session::try_perform`], recording a step when it
    /// changes the diagram and returning a lightweight [`PerformResult`].
    ///
    /// **A command that changes nothing records no step** (#285): `Noop` and `Invalid` leave the
    /// session, selection, and redo branch untouched, and the caller receives the typed result so
    /// it can report precondition failures.
    ///
    /// **The session is the only thing performed on, and the application keeps no copy of it.**
    /// Every command a slice adds goes through here, so the layer below stays the one that decides
    /// what a step is.
    ///
    /// **Callers hand it a command they have already written.** The state does not name a wrapped
    /// meaning for each one: the client builds the `Command` and this is the one place the session
    /// is changed by it.
    ///
    /// **Selection is reconciled from the step's scope**: a whole-diagram step (`Affected::Whole`)
    /// clears the selection and drops any active sub-mode, matching [`Self::walked_to`], while a
    /// single-figure step drops any selected identity that the diagram no longer holds.
    pub(crate) fn perform(&mut self, command: Command) -> PerformResult {
        let follow = match command {
            Command::Move { id, .. } | Command::Resize { id, .. } | Command::RotateLine { id } => {
                Some((id, None))
            }
            Command::MoveEndpoint { id, end, .. } => Some((id, Some(end))),
            _ => None,
        };
        match self.session.try_perform(command) {
            PerformOutcome::Applied { session, affected } => {
                self.session = session;
                self.reconcile_selection(affected);
                if let Some((id, end)) = follow {
                    match end {
                        Some(end) => self.ensure_endpoint_visible(id, end),
                        None => self.ensure_shape_visible(id),
                    }
                }
                PerformResult::Applied
            }
            PerformOutcome::Noop => PerformResult::Noop,
            PerformOutcome::Invalid(error) => PerformResult::Invalid(error),
        }
    }

    /// Reconciles the selection and active sub-mode after an applied command of scope `affected`.
    ///
    /// **A whole-diagram step clears selection and sub-mode** (matching [`Self::walked_to`]):
    /// commands such as `Clear`, `Import`, and whole-diagram batches replace or bulk-import the
    /// drawing, so prior selection and sub-mode no longer apply even when earlier identities remain.
    ///
    /// **A single-figure step drops only what it removed** (D6 of #378): Move, Resize, `SetStroke`
    /// and `SetText` rewrite the figure under the same identity so the selection survives, while a
    /// removal drops the removed member and ends any active sub-mode.
    fn reconcile_selection(&mut self, affected: Affected) {
        match affected {
            Affected::Whole => {
                self.selected.clear();
                self.sub_mode = None;
            }
            Affected::One(_) => {
                let diagram = self.session.diagram();
                let before = self.selected.len();
                self.selected
                    .retain(|&member| diagram.get(member).is_some());

                if self.selected.len() != before {
                    self.sub_mode = None;
                }
            }
        }
    }

    /// Gives back the step behind the session, if there is one.
    ///
    /// **The walk is the session's and the application keeps no copy of it** (§3 of the application
    /// model): one `Session::undo` moves the position, and the next frame is drawn from what the
    /// session holds then. At the oldest position nothing comes back, and the caller still owes the
    /// frame because its action was carried out.
    ///
    /// **The walk updates the selection from the step's scope** (#299, #478): the question is asked
    /// before the position moves. For `Affected::One(id)`, the frame after it inverts that figure —
    /// or leaves nothing selected when the restored diagram does not hold it (an undo of an `Add`).
    /// For `Affected::Whole`, the selection is cleared. Any active sub-mode drops either way.
    pub(crate) fn undo(&mut self) {
        let Some(affected) = self.session.affected_by_undo() else {
            return;
        };

        self.session = self.session.undo();
        self.walked_to(affected);
    }

    /// Gives back the step ahead of the session, if there is one.
    ///
    /// **The walk is the session's, here too**: one `Session::redo` moves the position, and the
    /// application keeps no copy of where the walk stands. At the newest position nothing comes
    /// back, and the caller still owes the frame.
    ///
    /// **The walk updates the selection from the step's scope, here too** (#299, #478): the answer
    /// is asked before the position moves. For `Affected::One(id)`, a figure the resulting diagram
    /// does not hold — a redo of a `Remove` — leaves nothing selected; for `Affected::Whole`, the
    /// selection is cleared. Any active sub-mode drops either way.
    pub(crate) fn redo(&mut self) {
        let Some(affected) = self.session.affected_by_redo() else {
            return;
        };

        self.session = self.session.redo();
        self.walked_to(affected);
    }

    /// Updates selection from `affected` (`One(id)` if present, empty for `Whole`) and ends any
    /// active sub-mode either way.
    ///
    /// **A figure the walk did not leave behind selects nothing** (D3 of #299): undo of an `Add` and
    /// redo of a `Remove` both take the figure the step touched out of the drawing, and a selection
    /// names a figure the diagram holds.
    ///
    /// **A whole-diagram step clears the selection** (#478 D5): crossing `Whole` leaves nothing
    /// selected, because nothing in the command distinguishes one figure.
    ///
    /// **The sub-mode always drops, even when the identity does not change** (D4): `select` would
    /// answer that nothing changed and keep it, and the step may have changed the very attribute the
    /// sub-mode edits — an endpoint, a stroke, a place in the order.
    ///
    /// **Nothing here moves the view** (D5): the origin is the state's, and a walk is not a scroll.
    fn walked_to(&mut self, affected: Affected) {
        match affected {
            Affected::One(id) => {
                let selection = self.session.diagram().get(id).map(|_| id);
                self.select(selection);
            }
            Affected::Whole => {
                self.selected.clear();
            }
        }
        self.sub_mode = None;
    }

    /// Whether a step is behind the session.
    ///
    /// **Read each frame to decide whether `Edit > Undo` is enabled**, and by the tests to tell a
    /// walk from a press that performed none.
    pub(crate) fn can_undo(&self) -> bool {
        self.session.can_undo()
    }

    /// Whether a step is ahead of the session.
    ///
    /// **Read each frame to decide whether `Edit > Redo` is enabled**, and by the tests for the
    /// same reason [`Self::can_undo`] is.
    pub(crate) fn can_redo(&self) -> bool {
        self.session.can_redo()
    }

    /// Whether the shape that owns `at` of the last frame's drawing is a member of the set or the
    /// focused attach target in [`SubMode::AttachSelect`].
    ///
    /// **This is where the inversion is decided, and it is decided from the record** (D1): a
    /// position nobody owns is never the selection, and an identity no cell records inverts
    /// nothing because no cell asks about it (rule 7).
    ///
    /// **Every member inverts** (D4 of #378): the question is membership, not equality with one
    /// identity, and no member is singled out.
    pub(crate) fn is_cell_selected(&self, at: Offset) -> bool {
        let Some(owner) = self.owner(at) else {
            return false;
        };
        self.selected.contains(&owner)
            || matches!(self.sub_mode, Some(SubMode::AttachSelect { target, .. }) if target == owner)
    }

    /// The offset into the last frame's drawing that the screen position `at` reaches, or `None`
    /// where the position is outside the interior.
    ///
    /// **The interior's corner is taken off, and the window's origin takes no part.** A click
    /// arrives as a column and a row of the screen, and the offset the window turns into the
    /// position `OwnerReader::owner` asks about is counted from the corner of the window the person
    /// saw — the scroll origin belongs to the plane rather than to the screen, and adding it here
    /// would ask about another cell (rule 1).
    pub(crate) fn offset_of(&self, at: Position) -> Option<Offset> {
        if !self.interior.contains(at) {
            return None;
        }

        Some(Offset {
            x: at.x - self.interior.x,
            y: at.y - self.interior.y,
        })
    }

    /// What a press at `at` lands on, as far as the region is concerned.
    ///
    /// **The interior is asked about before the border**: the window is inside the region's own
    /// rectangle, so the cell comes first and the frame drawn around it is the border — the
    /// keyboard's without being a cell of the drawing (rule 2 of #189).
    pub(crate) fn target_at(&self, at: Position) -> Target {
        if let Some(offset) = self.offset_of(at) {
            Target::Interior(offset)
        } else if self.region.contains(at) {
            Target::Border
        } else {
            Target::Nothing
        }
    }

    /// The region's own rectangle, border included, as the last frame drew it.
    ///
    /// **The outer rectangle and not the window** (rule 2 of #189): a press on the border gives the
    /// region the keyboard without landing in the drawing, and a press outside the rectangle
    /// belongs to another leaf or to none. Empty until the first frame is drawn.
    pub(crate) fn region(&self) -> Rect {
        self.region
    }

    /// The two bars' own state over `area`, for the widget that draws them and the one that reads a
    /// press on them.
    ///
    /// **The region is the area, because the bars sit on its border** (D4): the helper lays each of
    /// them on the block's own row or column, between the corners, so what it answers a press
    /// against is the rectangle the region drew rather than the window.
    pub(crate) fn scroll_area(&mut self, area: Rect) -> ScrollAreaState<'_> {
        ScrollAreaState::new()
            .area(area)
            .v_scroll(&mut self.vscroll)
            .h_scroll(&mut self.hscroll)
    }

    /// The same two states, for the widget that draws the bars into the border's run.
    ///
    /// **The area each bar is drawn into is the area a press is answered against**: the helper writes
    /// it as it draws, so a press is read against the bar the last frame put on the screen.
    pub(crate) fn scroll_states(&mut self) -> (&mut ScrollState, &mut ScrollState) {
        (&mut self.hscroll, &mut self.vscroll)
    }

    /// Applies what the bars answered, updating only the axis the received [`ScrollOutcome`]
    /// belongs to, and says whether the view moved.
    ///
    /// **Orthogonal axes never clobber each other**: a vertical outcome updates only `origin.y`
    /// from `vscroll`, and a horizontal outcome updates only `origin.x` from `hscroll`. Both bars
    /// are then resynchronized with the updated origin and current footprint.
    ///
    /// **A frame is owed only when the origin moved**: a turn the content refuses, and a press where
    /// the view already stands, changed nothing — but the bars took the event, so the answer is
    /// [`Reply::Consumed`] and the region's click does not read the same press again.
    pub(crate) fn scrolled(&mut self, answer: ScrollOutcome) -> Reply {
        enum ScrollAxis {
            Horizontal,
            Vertical,
        }

        let (axis, changed) = match answer {
            ScrollOutcome::Up(n) => (ScrollAxis::Vertical, self.vscroll.scroll_up(n)),
            ScrollOutcome::Down(n) => (ScrollAxis::Vertical, self.vscroll.scroll_down(n)),
            ScrollOutcome::VPos(at) => (ScrollAxis::Vertical, self.vscroll.set_offset(at)),
            ScrollOutcome::Left(n) => (ScrollAxis::Horizontal, self.hscroll.scroll_left(n)),
            ScrollOutcome::Right(n) => (ScrollAxis::Horizontal, self.hscroll.scroll_right(n)),
            ScrollOutcome::HPos(at) => (ScrollAxis::Horizontal, self.hscroll.set_offset(at)),
            // **`Changed` is the helper's own repaint signal and the application does not take it**:
            // it carries no offset, and what this application owes a frame for is an origin that
            // moved (D3), so there is nothing here to apply. Neither `ScrollAreaState` nor
            // `ScrollState` answers it today — a step, an offset or nothing at all is all they say —
            // and the assertion is what makes a helper that starts saying it a failing test rather
            // than a frame lost in silence.
            ScrollOutcome::Changed => {
                debug_assert!(false, "the bars answered with a repaint and no offset");
                return Reply::Consumed;
            }
            ScrollOutcome::Unchanged => return Reply::Consumed,
            ScrollOutcome::Continue => return Reply::Ignored,
        };

        if !changed {
            return Reply::Consumed;
        }

        let footprint = self.measure();
        let (across, down) = camera::axes(footprint, self.origin, self.interior);
        let origin = match axis {
            ScrollAxis::Horizontal => Pos {
                x: across.at(self.hscroll.offset()),
                y: self.origin.y,
            },
            ScrollAxis::Vertical => Pos {
                x: self.origin.x,
                y: down.at(self.vscroll.offset()),
            },
        };
        let moved = origin != self.origin;
        self.origin = origin;
        self.sync_scrollbars_with(footprint);

        if moved {
            Reply::Repaint
        } else {
            Reply::Consumed
        }
    }

    /// Draws the session's diagram into `interior` — the window, as the screen holds it — at the
    /// scroll origin, replacing whatever the frame before drew.
    ///
    /// **Single draw per frame**: because the free `i16` camera preserves `self.origin` without
    /// clamping it to the footprint, `redraw` traverses the diagram once through [`FootprintSink`],
    /// captures `footprint`, and then synchronizes `hscroll` and `vscroll` from
    /// `footprint ∪ first_screen((0, 0), interior) ∪ current_viewport(origin, interior)`.
    ///
    /// **The region is kept beside it** (rule 2 of #189): a press on the border gives the region
    /// the keyboard without landing in the window, so the outer rectangle is a fact of the frame
    /// the region answered and not one the interior can be asked for.
    pub(crate) fn redraw(&mut self, region: Rect, interior: Rect) {
        let mut buffer = Buffer::new(Window {
            origin: self.origin,
            size: Size {
                width: interior.width,
                height: interior.height,
            },
        });
        let footprint = {
            let mut sink = FootprintSink::new(&mut buffer);
            self.draw_session(&mut sink);
            sink.footprint()
        };
        self.buffer = buffer;
        self.footprint = footprint;
        self.interior = interior;
        self.region = region;
        self.sync_scrollbars_with(footprint);
    }

    /// Synchronizes `hscroll` and `vscroll` with `self.origin`, `self.interior`, and the current
    /// session's measured footprint.
    fn sync_scrollbars(&mut self) {
        let footprint = self.measure();
        self.sync_scrollbars_with(footprint);
    }

    /// Synchronizes `hscroll` and `vscroll` with `self.origin`, `self.interior`, and `footprint`.
    fn sync_scrollbars_with(&mut self, footprint: Option<Footprint>) {
        let (across, down) = camera::axes(footprint, self.origin, self.interior);
        across.place(&mut self.hscroll, self.origin.x);
        down.place(&mut self.vscroll, self.origin.y);
    }

    /// Renders `self.session.diagram()` into `sink`.
    fn draw_session(&self, sink: &mut impl StampSink) {
        #[cfg(test)]
        self.draw_calls.set(self.draw_calls.get() + 1);
        self.session.diagram().draw(sink);
    }

    /// How far the session's diagram reaches, measured on a drawing that keeps nothing.
    ///
    /// **The window is empty, so no cell of the traversal survives it**: what the answer holds is
    /// the stamps themselves, which lets centering, open-positioning, and scrollbar synchronization
    /// read the footprint before the next frame is drawn.
    fn measure(&self) -> Option<Footprint> {
        let mut buffer = Buffer::new(Window {
            origin: Pos { x: 0, y: 0 },
            size: Size {
                width: 0,
                height: 0,
            },
        });
        let mut sink = FootprintSink::new(&mut buffer);
        self.draw_session(&mut sink);

        sink.footprint()
    }

    /// Measures the rendered footprint of a single shape `id` in the current session.
    fn measure_shape(&self, id: ShapeId) -> Option<Footprint> {
        let mut sink = OwnerFootprintSink {
            target: id,
            footprint: None,
        };
        self.draw_session(&mut sink);
        sink.footprint
    }
}

/// A [`StampSink`] that records only the bounding box of stamps owned by `target`.
struct OwnerFootprintSink {
    target: ShapeId,
    footprint: Option<Footprint>,
}

impl StampSink for OwnerFootprintSink {
    fn stamp(&mut self, at: Pos, _cell: Cell, _mode: StampMode, owner: Option<ShapeId>) {
        if owner != Some(self.target) {
            return;
        }
        self.footprint = Some(match self.footprint {
            None => Footprint { min: at, max: at },
            Some(fp) => Footprint {
                min: Pos {
                    x: fp.min.x.min(at.x),
                    y: fp.min.y.min(at.y),
                },
                max: Pos {
                    x: fp.max.x.max(at.x),
                    y: fp.max.y.max(at.y),
                },
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Axis;
    use std::num::NonZeroU16;

    /// A description whose only shape is a light 4×3 box at `(2, 1)`.
    const A_BOX: &str = r#"{
        "next_id": 2,
        "shapes": [ { "kind": "box", "id": 1, "at": { "x": 2, "y": 1 },
                      "size": { "width": 4, "height": 3 }, "stroke": "light" } ]
    }"#;

    /// The description #176's examples argue D1 with: a light `4×3` box at `(0, 0)`, a double `2×2`
    /// box at `(10, 1)` and a seven-cell line at `(2, 4)`, so the drawing reaches `(11, 4)`.
    ///
    /// **A window of `5×3` is the interior of a small region**, which is the size the examples use:
    /// the drawing is larger than it on both axes, so the origin has room to move and the far end of
    /// that room is `(7, 2)`.
    const THE_EXAMPLE: &str = r#"{
        "next_id": 4,
        "shapes": [
            { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 },
              "size": { "width": 4, "height": 3 }, "stroke": "light" },
            { "kind": "box", "id": 2, "at": { "x": 10, "y": 1 },
              "size": { "width": 2, "height": 2 }, "stroke": "double" },
            { "kind": "line", "id": 3, "at": { "x": 2, "y": 4 },
              "len": 7, "orientation": "horizontal", "stroke": "light" }
        ]
    }"#;

    /// The region the example is shown through, and its interior: `5×3` at `(1, 1)` of the screen.
    const EXAMPLE_REGION: Rect = Rect::new(0, 0, 7, 5);
    const EXAMPLE_INTERIOR: Rect = Rect::new(1, 1, 5, 3);

    /// The diagram state over the diagram `json` describes.
    fn a_diagram_over(json: &str) -> DiagramState {
        let diagram =
            monospace_description::parse(json).expect("the test's description is readable");

        DiagramState::new(Session::new(diagram))
    }

    /// The glyph the last frame drew at `(x, y)` of its window, or `" "` where it drew none.
    fn at(state: &DiagramState, x: u16, y: u16) -> String {
        let catalog = monospace_glyph_sets::all();

        state
            .glyph(Offset { x, y }, &catalog)
            .unwrap_or(" ")
            .to_string()
    }

    /// Every glyph of the last frame's window, row by row.
    fn window_of(state: &DiagramState) -> Vec<String> {
        (0..EXAMPLE_INTERIOR.height)
            .map(|y| {
                (0..EXAMPLE_INTERIOR.width)
                    .map(|x| at(state, x, y))
                    .collect()
            })
            .collect()
    }

    /// **A state that has not drawn a frame has measured nothing**, and the first `redraw` is what
    /// measures the drawing: the box of `A_BOX` reaches `(5, 3)` from `(2, 1)`.
    #[test]
    fn a_state_that_has_not_drawn_a_frame_has_no_footprint() {
        let diagram =
            monospace_description::parse(A_BOX).expect("the test's description is readable");
        let mut state = DiagramState::new(Session::new(diagram));

        assert_eq!(
            state.footprint(),
            None,
            "a state that has drawn no frame reached somewhere"
        );

        state.redraw(Rect::new(0, 0, 20, 10), Rect::new(0, 0, 20, 10));

        assert_eq!(
            state.footprint(),
            Some(Footprint {
                min: Pos { x: 2, y: 1 },
                max: Pos { x: 5, y: 3 },
            }),
            "the first frame did not measure the drawing"
        );
    }

    /// The footprint of the last frame is the drawing's and not the interior's: the box of
    /// `A_BOX` stands at `(2, 1)` and is four by three, so it reaches `(5, 3)` whether the interior
    /// holds it or not.
    ///
    /// **The two interiors are the case**: one holds a single cell of the box and the other holds
    /// all of it, and the answer does not move. A record taken from the cells would give `(2, 1)`
    /// in the first, because the one cell the window holds is the box's corner.
    #[test]
    fn the_last_frames_footprint_is_the_diagrams() {
        let diagram =
            monospace_description::parse(A_BOX).expect("the test's description is readable");
        let mut state = DiagramState::new(Session::new(diagram));

        state.redraw(Rect::new(0, 0, 3, 2), Rect::new(0, 0, 1, 1));

        assert_eq!(
            state.footprint(),
            Some(Footprint {
                min: Pos { x: 2, y: 1 },
                max: Pos { x: 5, y: 3 },
            }),
            "the interior decided how far the drawing reaches"
        );

        state.redraw(Rect::new(0, 0, 20, 10), Rect::new(0, 0, 20, 10));

        assert_eq!(
            state.footprint(),
            Some(Footprint {
                min: Pos { x: 2, y: 1 },
                max: Pos { x: 5, y: 3 },
            }),
            "a larger interior changed the diagram's footprint"
        );
    }

    /// **The view opens at `(0, 0)`, whatever the drawing reaches** (rule 1). The example's content
    /// runs from `0` to `11` across and from `0` to `4` down, so the origin may lie between `0` and
    /// `7` and between `0` and `2` — and the first frame puts it at the near end of both.
    #[test]
    fn a_frame_opens_at_the_origin() {
        let mut state = a_diagram_over(THE_EXAMPLE);

        state.redraw(EXAMPLE_REGION, EXAMPLE_INTERIOR);

        assert_eq!(
            state.origin(),
            Pos { x: 0, y: 0 },
            "the first frame did not open on the first screen"
        );
        assert_eq!(
            at(&state, 0, 0),
            "┌",
            "the drawing's own corner is not in the window"
        );
    }

    /// **A drawing inside the first screen does not scroll** (rule 1). The content is the union of
    /// the drawing and the window at `(0, 0)`, so a box that fits leaves neither axis any room to
    /// travel and the frame opens where the drawing is.
    #[test]
    fn a_drawing_inside_the_first_screen_does_not_scroll() {
        let mut state = a_diagram_over(A_BOX);

        state.redraw(Rect::new(0, 0, 20, 10), Rect::new(1, 1, 18, 6));

        assert_eq!(
            state.origin(),
            Pos { x: 0, y: 0 },
            "a drawing inside the first screen opened somewhere else"
        );
        assert_eq!(
            state.hscroll.max_offset(),
            0,
            "the content is wider than the window it fits"
        );
        assert_eq!(
            state.vscroll.max_offset(),
            0,
            "the content is taller than the window it fits"
        );
    }

    /// **A window of no size has nothing to scroll** (D1). The content is the first screen, and a
    /// screen of no cells is no content at all: the region of a terminal too small to hold one draws
    /// no border and answers no click, so a bar claiming a reach of one there would be a bar that
    /// cannot be drawn and cannot be moved.
    #[test]
    fn a_window_of_no_size_has_nothing_to_scroll() {
        assert_eq!(
            Axis::of(None, 0, 0).span(),
            0,
            "a window of no size claims a cell the view can travel"
        );
        assert_eq!(
            Axis::of(None, 0, 18).span(),
            0,
            "a screen with nothing drawn claims a cell to travel"
        );
    }

    /// **The frame draws at the origin the content allows** (rule 2). At `(7, 2)`, the last value
    /// D1 allows for a `5×3` window, the window's right edge is the drawing's and its bottom edge is
    /// the drawing's: the double box's last row and the line's last two cells are all that is left.
    #[test]
    fn a_frame_draws_at_the_origin_the_content_allows() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        state.origin = Pos { x: 7, y: 2 };

        state.redraw(EXAMPLE_REGION, EXAMPLE_INTERIOR);

        assert_eq!(
            state.origin(),
            Pos { x: 7, y: 2 },
            "the frame moved an origin the content holds"
        );
        assert_eq!(
            window_of(&state).join("\n"),
            "   ╚╝\n     \n──   ",
            "the window does not hold what the drawing reaches at that origin"
        );
    }

    /// **Free `i16` camera preserves origins beyond the footprint across frames** (amending #176):
    /// redraw does not clamp `origin` back to the diagram footprint, and scrollbar ranges expand to
    /// cover the current viewport so the user can still scroll back.
    #[test]
    fn free_camera_preserves_origin_beyond_footprint_across_frames() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        state.origin = Pos { x: 20, y: 20 };

        state.redraw(EXAMPLE_REGION, EXAMPLE_INTERIOR);
        let first = window_of(&state);

        assert_eq!(
            state.origin(),
            Pos { x: 20, y: 20 },
            "redraw clamped a free camera origin back toward the footprint"
        );
        assert_eq!(state.hscroll.max_offset(), 20);
        assert_eq!(state.vscroll.max_offset(), 20);

        state.redraw(EXAMPLE_REGION, EXAMPLE_INTERIOR);

        assert_eq!(
            state.origin(),
            Pos { x: 20, y: 20 },
            "the frame that followed moved the view"
        );
        assert_eq!(
            window_of(&state),
            first,
            "the frame that followed drew another picture"
        );
    }

    /// **In-view mutations and shape removals keep the free camera where the user left it.** Moving
    /// a shape that stays inside the viewport leaves `origin` untouched, and removing off-screen or
    /// far shapes does not snap `origin` back to `(0, 0)`.
    #[test]
    fn a_content_change_keeps_the_origin() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        let finding = ShapeId::new(NonZeroU16::new(2).expect("2 is not zero"));
        let line = ShapeId::new(NonZeroU16::new(3).expect("3 is not zero"));
        state.origin = Pos { x: 7, y: 1 };
        state.redraw(EXAMPLE_REGION, EXAMPLE_INTERIOR);

        // Moving `finding` (at (10, 1), 2×2 -> (9, 1), 2×2) stays inside [7..=11, 1..=3].
        state.perform(Command::Move {
            id: finding,
            by: (-1, 0).into(),
        });
        state.redraw(EXAMPLE_REGION, EXAMPLE_INTERIOR);

        assert_eq!(
            state.origin(),
            Pos { x: 7, y: 1 },
            "an in-view move unexpectedly shifted the origin"
        );

        state.perform(Command::Remove { id: finding });
        state.perform(Command::Remove { id: line });
        state.redraw(EXAMPLE_REGION, EXAMPLE_INTERIOR);

        assert_eq!(
            state.origin(),
            Pos { x: 7, y: 1 },
            "removing shapes snapped the free camera away from where the user left it"
        );
    }

    /// **The removal is the session's, and it records the step #181 gives back.** One command is
    /// one step: there is something behind the position and nothing ahead of it.
    #[test]
    fn a_removal_leaves_the_session_one_step_further_on() {
        let diagram =
            monospace_description::parse(A_BOX).expect("the test's description is readable");
        let mut state = DiagramState::new(Session::new(diagram));
        let shape = ShapeId::new(NonZeroU16::new(1).expect("1 is not zero"));

        assert!(
            !state.session.can_undo(),
            "a fresh session has a step behind it"
        );

        state.perform(Command::Remove { id: shape });

        assert!(state.session.can_undo(), "the removal recorded no step");
        assert!(
            !state.session.can_redo(),
            "the removal recorded more than one step"
        );
        assert!(
            state.session.diagram().get(shape).is_none(),
            "the session still holds the removed shape"
        );
        assert_eq!(
            state.selected(),
            None,
            "the removal kept the identity it took out"
        );
    }

    /// **A command that removes the selected figure drops the selection**, and the sub-mode that
    /// belonged to it goes with the identity: the figure the selection named is no longer in the
    /// diagram, so there is nothing left to select.
    #[test]
    fn a_command_that_removes_the_selected_figure_drops_the_selection() {
        let selected = ShapeId::new(NonZeroU16::new(1).expect("1 is not zero"));

        for sub_mode in [
            SubMode::StrokeSelect,
            SubMode::OrderMode,
            SubMode::Endpoint(End::From),
            SubMode::Endpoint(End::To),
            SubMode::TerminalSelect(End::From),
            SubMode::TerminalSelect(End::To),
            SubMode::LeavingSelect(End::From),
            SubMode::LeavingSelect(End::To),
            SubMode::AttachSelect {
                end: End::From,
                target: ShapeId::new(NonZeroU16::new(2).expect("2 is not zero")),
            },
        ] {
            let mut state = a_diagram_over(THE_EXAMPLE);
            state.select(Some(selected));
            state.set_sub_mode(Some(sub_mode));
            state.perform(Command::Remove { id: selected });

            assert_eq!(
                state.selected(),
                None,
                "the selection named a figure the diagram lost"
            );
            assert_eq!(
                state.sub_mode(),
                None,
                "the sub-mode survived the figure it belonged to"
            );
        }
    }

    #[test]
    fn sub_mode_parent_returns_expected_parent() {
        assert_eq!(
            SubMode::TerminalSelect(End::From).parent(),
            Some(SubMode::Endpoint(End::From))
        );
        assert_eq!(
            SubMode::TerminalSelect(End::To).parent(),
            Some(SubMode::Endpoint(End::To))
        );
        assert_eq!(
            SubMode::LeavingSelect(End::From).parent(),
            Some(SubMode::Endpoint(End::From))
        );
        assert_eq!(
            SubMode::LeavingSelect(End::To).parent(),
            Some(SubMode::Endpoint(End::To))
        );
        assert_eq!(SubMode::StrokeSelect.parent(), None);
        assert_eq!(SubMode::OrderMode.parent(), None);
        assert_eq!(SubMode::Endpoint(End::From).parent(), None);
        assert_eq!(SubMode::Endpoint(End::To).parent(), None);
    }

    /// **A command that removes another figure keeps the selection.** The rule asks whether the
    /// diagram still holds the figure the selection names, so a removal that takes another one away
    /// changes nothing here. This is what distinguishes the state's rule from a cleanup tied to the
    /// command's name: `Delete` could never produce this case.
    #[test]
    fn a_command_that_removes_another_figure_keeps_the_selection() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        let selected = ShapeId::new(NonZeroU16::new(1).expect("1 is not zero"));
        let other = ShapeId::new(NonZeroU16::new(2).expect("2 is not zero"));

        state.select(Some(selected));
        state.perform(Command::Remove { id: other });

        assert!(
            state.session.diagram().get(other).is_none(),
            "the session still holds the figure the command removed"
        );
        assert_eq!(
            state.selected(),
            Some(selected),
            "the selection named a figure the diagram still holds"
        );
    }

    /// **The movement is the session's too, and it records one step.** The figure stays under its
    /// identity and there is a step behind the position, which is what `Undo` gives back.
    #[test]
    fn a_move_leaves_the_session_one_step_further_on() {
        let diagram =
            monospace_description::parse(A_BOX).expect("the test's description is readable");
        let mut state = DiagramState::new(Session::new(diagram));
        let shape = ShapeId::new(NonZeroU16::new(1).expect("1 is not zero"));

        state.perform(Command::Move {
            id: shape,
            by: (1, 0).into(),
        });

        assert!(state.session.can_undo(), "the move recorded no step");
        assert!(
            !state.session.can_redo(),
            "the move recorded more than one step"
        );
        assert!(
            state.session.diagram().get(shape).is_some(),
            "the session lost the shape it moved"
        );
    }

    /// **The resize is the session's too, and it records one step.**
    #[test]
    fn a_resize_leaves_the_session_one_step_further_on() {
        let diagram =
            monospace_description::parse(A_BOX).expect("the test's description is readable");
        let mut state = DiagramState::new(Session::new(diagram));
        let shape = ShapeId::new(NonZeroU16::new(1).expect("1 is not zero"));

        state.perform(Command::Resize {
            id: shape,
            by: (1, 0).into(),
        });

        assert!(state.session.can_undo(), "the resize recorded no step");
        assert!(
            !state.session.can_redo(),
            "the resize recorded more than one step"
        );
        let Some(monospace_diagram::Shape::Box { size, .. }) = state.session.diagram().get(shape)
        else {
            panic!("expected box");
        };
        assert_eq!(size.width, 5);
    }

    /// **The walk stops at both ends of the history.** An undo at the oldest position and a redo at
    /// the newest give nothing back, and the step between them is the one the removal recorded.
    #[test]
    fn undo_and_redo_stop_at_the_ends_of_the_history() {
        let diagram =
            monospace_description::parse(A_BOX).expect("the test's description is readable");
        let mut state = DiagramState::new(Session::new(diagram));
        let shape = ShapeId::new(NonZeroU16::new(1).expect("1 is not zero"));

        state.undo();

        assert!(
            state.session.diagram().get(shape).is_some(),
            "the undo at the oldest position took the box out"
        );

        state.perform(Command::Remove { id: shape });

        assert!(
            state.session.diagram().get(shape).is_none(),
            "the removal kept the box"
        );
        assert!(!state.can_redo(), "the removal left a step ahead");

        state.undo();

        assert!(
            state.session.diagram().get(shape).is_some(),
            "the undo did not give the box back"
        );
        assert!(!state.can_undo(), "one step back left another behind it");
        assert!(state.can_redo(), "the undo left nothing to redo");

        state.redo();

        assert!(
            state.session.diagram().get(shape).is_none(),
            "the redo did not take the box out again"
        );
        assert!(
            !state.can_redo(),
            "one step forward left another ahead of it"
        );
        assert!(state.can_undo(), "the redo left nothing to undo");

        state.redo();

        assert!(
            state.session.diagram().get(shape).is_none(),
            "the redo at the newest position took the box out of nothing"
        );
        assert!(
            !state.can_redo(),
            "the redo at the newest position recorded a step"
        );
    }

    #[test]
    fn the_session_is_exposed() {
        let diagram =
            monospace_description::parse(A_BOX).expect("the test's description is readable");
        let state = DiagramState::new(Session::new(diagram));
        assert!(!state.session().can_undo());
    }

    /// **A walk selects the figure its step touched, and takes the selection from whatever held it**
    /// (#299, rules 6, 7, 9 and 10).
    ///
    /// **The figure is the step's, not the selection's**: the box is moved, another figure is
    /// clicked, and giving the move back selects the box that moved rather than the one in hand. The
    /// undo of a removal selects the figure it brings back, and the redo of the move selects it
    /// again, which is the same rule from the other end of the walk.
    #[test]
    fn undo_and_redo_select_the_figure_the_step_touched() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        let moved = ShapeId::new(NonZeroU16::new(1).expect("1 is not zero"));
        let other = ShapeId::new(NonZeroU16::new(2).expect("2 is not zero"));

        state.perform(Command::Move {
            id: moved,
            by: (1, 0).into(),
        });
        state.select(Some(other));

        state.undo();

        assert_eq!(
            state.selected(),
            Some(moved),
            "the walk kept the figure that was in hand rather than the one the step moved"
        );

        state.select(None);

        state.redo();

        assert_eq!(
            state.selected(),
            Some(moved),
            "the redo did not select the figure it moved"
        );

        state.select(Some(other));
        state.perform(Command::Remove { id: other });

        state.undo();

        assert_eq!(
            state.selected(),
            Some(other),
            "undo of a removal did not select the figure it brought back"
        );
    }

    /// **A walk selects nothing when the diagram it produced does not hold the figure the step
    /// touched** (#299, rule 8).
    ///
    /// **Both directions are the same absence**: an undo of an `Add` and a redo of a `Remove` take
    /// the figure out of the drawing, and a selection names a figure the diagram holds — so the
    /// application is left in `IDLE`, which is #297's answer for the two cases where it survives.
    #[test]
    fn a_walk_selects_nothing_when_the_figure_is_gone() {
        let diagram =
            monospace_description::parse(A_BOX).expect("the test's description is readable");
        let mut state = DiagramState::new(Session::new(diagram));
        let shape = ShapeId::new(NonZeroU16::new(1).expect("1 is not zero"));

        let added = state.add_shape(Shape::Line {
            at: Pos { x: 0, y: 0 },
            len: 2,
            orientation: Orientation::Horizontal,
            stroke: Stroke::from("light"),
        });
        assert_eq!(
            state.selected(),
            Some(added),
            "the added figure was not selected, so the test proves nothing"
        );

        state.undo();

        assert!(
            state.session().diagram().get(added).is_none(),
            "the undo kept the figure it was supposed to take out"
        );
        assert_eq!(
            state.selected(),
            None,
            "the undo selected the figure it took out"
        );

        state.redo();
        assert_eq!(
            state.selected(),
            Some(added),
            "the redo did not select the figure it brought back"
        );

        state.perform(Command::Remove { id: shape });
        state.undo();
        assert_eq!(
            state.selected(),
            Some(shape),
            "the undo selected nothing when a removal came back"
        );

        state.redo();

        assert!(
            state.session().diagram().get(shape).is_none(),
            "the redo kept the figure it was supposed to take out"
        );
        assert_eq!(
            state.selected(),
            None,
            "the redo selected the figure it took out"
        );
    }

    /// **An effective walk ends any active sub-mode, even when the selected identity does not
    /// change** (#299, rules 3 and 11 of the specification, D4).
    ///
    /// **The second half is the one that matters**: the walk selects the figure that was already
    /// selected, `select` answers that nothing changed, and the sub-mode still drops — because the
    /// step may have changed the very attribute the sub-mode edits.
    #[test]
    fn an_effective_walk_ends_the_sub_mode() {
        let diagram =
            monospace_description::parse(A_BOX).expect("the test's description is readable");
        let mut state = DiagramState::new(Session::new(diagram));
        let shape = ShapeId::new(NonZeroU16::new(1).expect("1 is not zero"));

        state.perform(Command::Move {
            id: shape,
            by: (1, 0).into(),
        });
        state.select(Some(shape));
        state.set_sub_mode(Some(SubMode::StrokeSelect));

        state.undo();

        assert_eq!(
            state.selected(),
            Some(shape),
            "the undo did not select the figure the step moved"
        );
        assert_eq!(state.sub_mode(), None, "the undo kept the sub-mode");

        state.select(Some(shape));
        state.set_sub_mode(Some(SubMode::StrokeSelect));

        state.redo();

        assert_eq!(
            state.selected(),
            Some(shape),
            "the redo moved the selection off the figure it moved"
        );
        assert_eq!(
            state.sub_mode(),
            None,
            "the redo kept a sub-mode over the attribute its step changed"
        );
    }

    /// **A walk with nothing to give changes neither the selection nor the sub-mode** (#299,
    /// rule 12).
    ///
    /// **The press is still carried out and the frame still owed**, which is the caller's business;
    /// what is held here is that the state is untouched.
    #[test]
    fn a_walk_with_nothing_to_give_changes_nothing() {
        let diagram =
            monospace_description::parse(A_BOX).expect("the test's description is readable");
        let mut state = DiagramState::new(Session::new(diagram));
        let shape = ShapeId::new(NonZeroU16::new(1).expect("1 is not zero"));

        state.perform(Command::Move {
            id: shape,
            by: (1, 0).into(),
        });
        state.select(Some(shape));
        state.set_sub_mode(Some(SubMode::StrokeSelect));

        assert!(
            !state.can_redo(),
            "the walk left a step ahead, so this holds nothing"
        );
        state.redo();

        assert_eq!(
            state.selected(),
            Some(shape),
            "the ineffective redo cleared the selection"
        );
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::StrokeSelect),
            "the ineffective redo cleared the sub-mode"
        );

        state.undo();
        state.select(Some(shape));
        state.set_sub_mode(Some(SubMode::StrokeSelect));

        assert!(
            !state.can_undo(),
            "the walk left a step behind, so this holds nothing"
        );
        state.undo();

        assert_eq!(
            state.selected(),
            Some(shape),
            "the ineffective undo cleared the selection"
        );
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::StrokeSelect),
            "the ineffective undo cleared the sub-mode"
        );
    }

    /// **A walk does not move the view, and a figure it selects off-screen stays off-screen**
    /// (#299, rule 13 and D5).
    ///
    /// **The figure is moved while the view stands at the far end of the content**, so the step's
    /// own figure is outside the window; the walk selects it and no cell of the window inverts.
    #[test]
    fn a_walk_keeps_the_view() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        let first = ShapeId::new(NonZeroU16::new(1).expect("1 is not zero"));
        state.redraw(EXAMPLE_REGION, EXAMPLE_INTERIOR);

        state.perform(Command::Move {
            id: first,
            by: (1, 0).into(),
        });
        state.origin = Pos { x: 7, y: 2 };
        state.redraw(EXAMPLE_REGION, EXAMPLE_INTERIOR);
        let view = state.origin();

        state.undo();

        assert_eq!(
            state.origin(),
            view,
            "the undo scrolled the figure into view"
        );
        assert_eq!(
            state.selected(),
            Some(first),
            "the undo did not select the figure it moved"
        );
        assert!(
            (0..EXAMPLE_INTERIOR.width)
                .all(|x| (0..EXAMPLE_INTERIOR.height)
                    .all(|y| !state.is_cell_selected(Offset { x, y }))),
            "the window inverts a cell, so the selected figure is on screen"
        );

        state.redraw(EXAMPLE_REGION, EXAMPLE_INTERIOR);
        assert_eq!(
            state.origin(),
            view,
            "the frame after the undo moved the view"
        );

        state.redo();

        assert_eq!(
            state.origin(),
            view,
            "the redo scrolled the figure into view"
        );
        assert_eq!(
            state.selected(),
            Some(first),
            "the redo did not select the figure it moved"
        );
    }

    #[test]
    fn select_next_and_select_previous_cycle_in_drawing_order_and_wrap() {
        let mut empty = DiagramState::new(Session::new(monospace_diagram::Diagram::new()));
        assert!(!empty.select_next());
        assert!(!empty.select_previous());
        assert_eq!(empty.selected(), None);

        let single_diagram =
            monospace_description::parse(A_BOX).expect("the test's description is readable");
        let mut single = DiagramState::new(Session::new(single_diagram));
        let id1 = ShapeId::new(NonZeroU16::new(1).expect("1 is not zero"));
        assert!(single.select_next());
        assert_eq!(single.selected(), Some(id1));
        assert!(!single.select_next());
        assert_eq!(single.selected(), Some(id1));
        assert!(!single.select_previous());
        assert_eq!(single.selected(), Some(id1));

        let three_shapes = r#"{
            "next_id": 4,
            "shapes": [
                { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 }, "stroke": "light" },
                { "kind": "box", "id": 2, "at": { "x": 6, "y": 0 }, "size": { "width": 4, "height": 3 }, "stroke": "light" },
                { "kind": "box", "id": 3, "at": { "x": 12, "y": 0 }, "size": { "width": 4, "height": 3 }, "stroke": "light" }
            ]
        }"#;
        let diagram = monospace_description::parse(three_shapes).expect("valid description");
        let mut state = DiagramState::new(Session::new(diagram));
        let id2 = ShapeId::new(NonZeroU16::new(2).expect("2 is not zero"));
        let id3 = ShapeId::new(NonZeroU16::new(3).expect("3 is not zero"));

        assert!(state.select_next());
        assert_eq!(state.selected(), Some(id1));
        assert!(state.select_next());
        assert_eq!(state.selected(), Some(id2));
        assert!(state.select_next());
        assert_eq!(state.selected(), Some(id3));
        assert!(state.select_next());
        assert_eq!(state.selected(), Some(id1));

        assert!(state.select_previous());
        assert_eq!(state.selected(), Some(id3));
        assert!(state.select_previous());
        assert_eq!(state.selected(), Some(id2));
        assert!(state.select_previous());
        assert_eq!(state.selected(), Some(id1));

        state.select(None);
        assert!(state.select_previous());
        assert_eq!(state.selected(), Some(id3));
    }

    #[test]
    fn create_box_creates_default_5x5_box_at_viewport_center_and_selects_it() {
        let mut state = DiagramState::new(Session::new(monospace_diagram::Diagram::new()));
        state.redraw(Rect::new(0, 0, 20, 10), Rect::new(0, 0, 20, 10));
        assert_eq!(state.viewport_center(), Pos { x: 10, y: 5 });

        let box_id = state.create_box();
        assert_eq!(state.selected(), Some(box_id));
        assert_eq!(state.sub_mode(), None);

        let shape = state.selected_shape().expect("box is in diagram");
        assert_eq!(
            shape,
            &Shape::Box {
                at: Pos { x: 10, y: 5 },
                size: Size {
                    width: 5,
                    height: 5
                },
                stroke: Stroke::from("light"),
                fill: None,
                text: None,
            }
        );

        // Undo removes the box
        state.session = state.session.undo();
        assert_eq!(state.session.diagram().shape_count(), 0);
    }

    #[test]
    fn create_line_creates_vertical_line_on_scrolled_viewport_and_selects_it() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        // Scrolled viewport where origin != (0, 0)
        state.origin = Pos { x: 6, y: 2 };
        state.redraw(EXAMPLE_REGION, EXAMPLE_INTERIOR);
        let center = state.viewport_center();
        assert_eq!(
            center,
            Pos {
                x: state.origin().x + EXAMPLE_INTERIOR.width.cast_signed() / 2,
                y: state.origin().y + EXAMPLE_INTERIOR.height.cast_signed() / 2,
            }
        );

        let prior_count = state.session.diagram().shape_count();
        let line_id = state.create_line();
        assert_eq!(state.selected(), Some(line_id));
        assert_eq!(state.sub_mode(), None);
        assert_eq!(state.session.diagram().shape_count(), prior_count + 1);

        let shape = state.selected_shape().expect("line is in diagram");
        assert_eq!(
            shape,
            &Shape::Line {
                at: center,
                len: 5,
                orientation: Orientation::Vertical,
                stroke: Stroke::from("light"),
            }
        );

        // Undo removes the line
        state.session = state.session.undo();
        assert_eq!(state.session.diagram().shape_count(), prior_count);
    }

    #[test]
    fn create_connector_creates_detached_connector_with_terminals_and_selects_it() {
        use monospace_diagram::EndpointAt;

        let mut state = DiagramState::new(Session::new(monospace_diagram::Diagram::new()));
        state.redraw(Rect::new(0, 0, 16, 8), Rect::new(0, 0, 16, 8));
        let center = state.viewport_center();
        assert_eq!(center, Pos { x: 8, y: 4 });

        let conn_id = state.create_connector();
        assert_eq!(state.selected(), Some(conn_id));
        assert_eq!(state.sub_mode(), None);

        let shape = state.selected_shape().expect("connector is in diagram");
        let Shape::Connector { from, to, stroke } = shape else {
            panic!("expected connector shape");
        };
        assert_eq!(
            from.at,
            EndpointAt::Absolute {
                at: Pos { x: 8, y: 4 },
                leaving: Direction::Right,
            }
        );
        assert_eq!(
            from.terminal,
            Terminal::Symbol {
                style: SymbolStyleName::from("outline"),
            }
        );
        assert_eq!(
            to.at,
            EndpointAt::Absolute {
                at: Pos { x: 13, y: 9 },
                leaving: Direction::Left,
            }
        );
        assert_eq!(
            to.terminal,
            Terminal::Symbol {
                style: SymbolStyleName::from("solid"),
            }
        );
        assert_eq!(*stroke, Stroke::from("light"));

        // Undo restores prior diagram
        state.session = state.session.undo();
        assert_eq!(state.session.diagram().shape_count(), 0);
    }

    #[test]
    fn entering_attach_select_focuses_the_first_candidate_in_drawing_order() {
        let text = r#"{
            "next_id": 4,
            "shapes": [
                { "kind": "line", "id": 1, "at": { "x": 0, "y": 0 }, "len": 3, "orientation": "horizontal", "stroke": "light" },
                { "kind": "box", "id": 2, "at": { "x": 5, "y": 5 }, "size": { "width": 4, "height": 3 }, "stroke": "light" },
                { "kind": "connector", "id": 3,
                  "from": { "at": { "kind": "point", "x": 10, "y": 10 }, "leaving": "right", "terminal": { "kind": "arm" } },
                  "to": { "at": { "kind": "point", "x": 15, "y": 10 }, "leaving": "left", "terminal": { "kind": "arm" } },
                  "stroke": "light" }
            ]
        }"#;
        let mut state = a_diagram_over(text);
        let id1 = ShapeId::new(NonZeroU16::new(1).unwrap());
        let id3 = ShapeId::new(NonZeroU16::new(3).unwrap());

        state.select(Some(id3));
        state.set_sub_mode(Some(SubMode::Endpoint(End::From)));

        assert!(state.enter_attach_select());
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id1,
            })
        );

        // When there are no attachable candidates
        let text_no_candidates = r#"{
            "next_id": 2,
            "shapes": [
                { "kind": "connector", "id": 1,
                  "from": { "at": { "kind": "point", "x": 0, "y": 0 }, "leaving": "right", "terminal": { "kind": "arm" } },
                  "to": { "at": { "kind": "point", "x": 5, "y": 0 }, "leaving": "left", "terminal": { "kind": "arm" } },
                  "stroke": "light" }
            ]
        }"#;
        let mut state_none = a_diagram_over(text_no_candidates);
        state_none.select(Some(ShapeId::new(NonZeroU16::new(1).unwrap())));
        state_none.set_sub_mode(Some(SubMode::Endpoint(End::From)));
        assert!(!state_none.enter_attach_select());
        assert_eq!(state_none.sub_mode(), Some(SubMode::Endpoint(End::From)));
    }

    #[test]
    fn attach_select_tab_and_shift_tab_wrap_over_boxes_and_lines_only() {
        let text = r#"{
            "next_id": 5,
            "shapes": [
                { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 }, "stroke": "light" },
                { "kind": "connector", "id": 2,
                  "from": { "at": { "kind": "point", "x": 5, "y": 0 }, "leaving": "right", "terminal": { "kind": "arm" } },
                  "to": { "at": { "kind": "point", "x": 10, "y": 0 }, "leaving": "left", "terminal": { "kind": "arm" } },
                  "stroke": "light" },
                { "kind": "line", "id": 3, "at": { "x": 15, "y": 0 }, "len": 4, "orientation": "horizontal", "stroke": "light" },
                { "kind": "box", "id": 4, "at": { "x": 20, "y": 0 }, "size": { "width": 3, "height": 3 }, "stroke": "light" }
            ]
        }"#;
        let mut state = a_diagram_over(text);
        let id1 = ShapeId::new(NonZeroU16::new(1).unwrap());
        let id2 = ShapeId::new(NonZeroU16::new(2).unwrap());
        let id3 = ShapeId::new(NonZeroU16::new(3).unwrap());
        let id4 = ShapeId::new(NonZeroU16::new(4).unwrap());

        state.select(Some(id2));
        state.set_sub_mode(Some(SubMode::AttachSelect {
            end: End::From,
            target: id1,
        }));

        // Forward wrap: 1 -> 3 -> 4 -> 1 (skipping connector 2)
        assert!(state.focus_next_attach_target());
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id3,
            })
        );
        assert!(state.focus_next_attach_target());
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id4,
            })
        );
        assert!(state.focus_next_attach_target());
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id1,
            })
        );

        // Backward wrap: 1 -> 4 -> 3 -> 1
        assert!(state.focus_previous_attach_target());
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id4,
            })
        );
        assert!(state.focus_previous_attach_target());
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id3,
            })
        );
        assert!(state.focus_previous_attach_target());
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id1,
            })
        );
    }

    #[test]
    fn attach_select_ignores_a_connector_or_empty_cell_as_a_target() {
        let text = r#"{
            "next_id": 3,
            "shapes": [
                { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 }, "stroke": "light" },
                { "kind": "connector", "id": 2,
                  "from": { "at": { "kind": "point", "x": 5, "y": 0 }, "leaving": "right", "terminal": { "kind": "arm" } },
                  "to": { "at": { "kind": "point", "x": 10, "y": 0 }, "leaving": "left", "terminal": { "kind": "arm" } },
                  "stroke": "light" }
            ]
        }"#;
        let mut state = a_diagram_over(text);
        let id1 = ShapeId::new(NonZeroU16::new(1).unwrap());
        let id2 = ShapeId::new(NonZeroU16::new(2).unwrap());
        let non_existent = ShapeId::new(NonZeroU16::new(99).unwrap());

        state.select(Some(id2));
        state.set_sub_mode(Some(SubMode::AttachSelect {
            end: End::From,
            target: id1,
        }));

        // Ignored when target is a connector
        assert!(!state.focus_attach_target(id2));
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id1,
            })
        );

        // Ignored when target does not exist
        assert!(!state.focus_attach_target(non_existent));
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id1,
            })
        );
    }

    #[test]
    fn attach_select_focus_does_not_touch_the_session_or_the_selection() {
        let text = r#"{
            "next_id": 4,
            "shapes": [
                { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 }, "stroke": "light" },
                { "kind": "box", "id": 2, "at": { "x": 10, "y": 0 }, "size": { "width": 4, "height": 3 }, "stroke": "light" },
                { "kind": "connector", "id": 3,
                  "from": { "at": { "kind": "point", "x": 5, "y": 0 }, "leaving": "right", "terminal": { "kind": "arm" } },
                  "to": { "at": { "kind": "point", "x": 10, "y": 0 }, "leaving": "left", "terminal": { "kind": "arm" } },
                  "stroke": "light" }
            ]
        }"#;
        let mut state = a_diagram_over(text);
        let id3 = ShapeId::new(NonZeroU16::new(3).unwrap());

        state.select(Some(id3));
        state.set_sub_mode(Some(SubMode::Endpoint(End::From)));

        let initial_shapes = state.session().diagram().shape_count();
        let can_undo = state.can_undo();
        let selected = state.selected();

        assert!(state.enter_attach_select());
        assert!(state.focus_next_attach_target());
        assert!(state.focus_previous_attach_target());

        assert_eq!(state.session().diagram().shape_count(), initial_shapes);
        assert_eq!(state.can_undo(), can_undo);
        assert_eq!(state.selected(), selected);
    }

    #[test]
    fn attach_select_parent_is_endpoint() {
        let target = ShapeId::new(NonZeroU16::new(1).expect("1 is not zero"));
        assert_eq!(
            SubMode::AttachSelect {
                end: End::From,
                target,
            }
            .parent(),
            Some(SubMode::Endpoint(End::From))
        );
        assert_eq!(
            SubMode::AttachSelect {
                end: End::To,
                target,
            }
            .parent(),
            Some(SubMode::Endpoint(End::To))
        );
    }

    #[test]
    fn attach_select_ends_on_undo() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        let center = state.viewport_center();
        let _conn_id = state.add_shape(Shape::Connector {
            from: Endpoint::absolute(
                center,
                Direction::Right,
                Terminal::Symbol {
                    style: SymbolStyleName::from("outline"),
                },
            ),
            to: Endpoint::absolute(
                Pos {
                    x: center.x.saturating_add(5),
                    y: center.y.saturating_add(5),
                },
                Direction::Left,
                Terminal::Symbol {
                    style: SymbolStyleName::from("solid"),
                },
            ),
            stroke: Stroke::from("light"),
        });

        assert!(state.can_undo());
        let target = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.set_sub_mode(Some(SubMode::AttachSelect {
            end: End::From,
            target,
        }));

        state.undo();
        assert_eq!(state.selected(), None);
        assert_eq!(state.sub_mode(), None);
    }

    #[test]
    fn is_cell_selected_inverts_the_attach_target_and_the_selected_connector() {
        let text = r#"{
            "next_id": 4,
            "shapes": [
                { "kind": "connector", "id": 1,
                  "from": { "at": { "kind": "point", "x": 0, "y": 0 }, "leaving": "right", "terminal": { "kind": "arm" } },
                  "to": { "at": { "kind": "point", "x": 4, "y": 0 }, "leaving": "left", "terminal": { "kind": "arm" } },
                  "stroke": "light" },
                { "kind": "box", "id": 2, "at": { "x": 10, "y": 0 }, "size": { "width": 4, "height": 3 }, "stroke": "light" },
                { "kind": "line", "id": 3, "at": { "x": 20, "y": 0 }, "len": 3, "orientation": "horizontal", "stroke": "light" }
            ]
        }"#;
        let mut state = a_diagram_over(text);
        state.redraw(Rect::new(0, 0, 30, 10), Rect::new(0, 0, 30, 10));

        let id1 = ShapeId::new(NonZeroU16::new(1).unwrap());
        let id2 = ShapeId::new(NonZeroU16::new(2).unwrap());
        let id3 = ShapeId::new(NonZeroU16::new(3).unwrap());

        state.select(Some(id1));
        state.set_sub_mode(Some(SubMode::AttachSelect {
            end: End::From,
            target: id2,
        }));

        // The selected connector's cell is inverted
        assert!(state.is_cell_selected(Offset { x: 0, y: 0 }));
        assert_eq!(state.owner(Offset { x: 0, y: 0 }), Some(id1));

        // The focused attach target box's cell is inverted
        assert!(state.is_cell_selected(Offset { x: 10, y: 0 }));
        assert_eq!(state.owner(Offset { x: 10, y: 0 }), Some(id2));

        // Other shapes are NOT inverted
        assert!(!state.is_cell_selected(Offset { x: 20, y: 0 }));
        assert_eq!(state.owner(Offset { x: 20, y: 0 }), Some(id3));

        // Empty cells are NOT inverted
        assert!(!state.is_cell_selected(Offset { x: 28, y: 8 }));
        assert_eq!(state.owner(Offset { x: 28, y: 8 }), None);
    }

    #[test]
    fn duplicate_selected_offsets_box_and_line_leaving_existing_attachments_intact() {
        let text = r#"{
            "next_id": 4,
            "shapes": [
                { "kind": "box", "id": 1, "at": { "x": 1, "y": 1 }, "size": { "width": 6, "height": 3 }, "stroke": "double", "fill": "░", "text": "API" },
                { "kind": "line", "id": 2, "at": { "x": 10, "y": 2 }, "len": 7, "orientation": "vertical", "stroke": "heavy" },
                { "kind": "connector", "id": 3,
                  "from": { "at": { "kind": "reference", "shape": 1, "anchor": "right", "offset": { "dx": 0, "dy": 0 }, "out": 0 }, "terminal": { "kind": "arm" } },
                  "to": { "at": { "kind": "point", "x": 10, "y": 3 }, "leaving": "left", "terminal": { "kind": "symbol", "style": "solid" } },
                  "stroke": "double" }
            ]
        }"#;
        let mut state = a_diagram_over(text);

        // When no shape is selected, duplicate_selected returns NoSelection.
        assert_eq!(state.selected(), None);
        assert_eq!(state.duplicate_selected(), DuplicateOutcome::NoSelection);

        let box_id = ShapeId::new(NonZeroU16::new(1).unwrap());
        let line_id = ShapeId::new(NonZeroU16::new(2).unwrap());
        let conn_id = ShapeId::new(NonZeroU16::new(3).unwrap());

        // 1. Duplicate the Box (#1 -> #4): displaced by (+2, +1), placed at front, selected.
        state.select(Some(box_id));
        let expected_box = state
            .selected_shape()
            .unwrap()
            .displaced_by(DUPLICATE_OFFSET);
        let DuplicateOutcome::Duplicated(dup_box_id) = state.duplicate_selected() else {
            panic!("expected box to duplicate");
        };
        assert_eq!(dup_box_id, ShapeId::new(NonZeroU16::new(4).unwrap()));
        assert_eq!(state.selected(), Some(dup_box_id));
        assert_eq!(state.selected_shape(), Some(&expected_box));
        assert!(matches!(
            state.selected_shape(),
            Some(Shape::Box {
                at: Pos { x: 3, y: 2 },
                ..
            })
        ));
        assert_eq!(
            state.session.diagram().shapes().last().map(|(id, _)| id),
            Some(dup_box_id)
        );

        // Existing connector #3 still references original box #1, not duplicate #4.
        let (_, conn_shape) = state
            .session
            .diagram()
            .shapes()
            .find(|(id, _)| *id == conn_id)
            .expect("connector #3 exists");
        let Shape::Connector { from, .. } = conn_shape else {
            panic!("expected connector");
        };
        assert_eq!(
            from.at,
            EndpointAt::Reference(monospace_diagram::Reference {
                id: box_id,
                anchor: monospace_diagram::Anchor::Right,
                offset: Delta { dx: 0, dy: 0 },
                out: 0,
            })
        );

        // 2. Duplicate the Line (#2 -> #5): displaced by (+2, +1), placed at front, selected.
        state.select(Some(line_id));
        let expected_line = state
            .selected_shape()
            .unwrap()
            .displaced_by(DUPLICATE_OFFSET);
        let DuplicateOutcome::Duplicated(dup_line_id) = state.duplicate_selected() else {
            panic!("expected line to duplicate");
        };
        assert_eq!(dup_line_id, ShapeId::new(NonZeroU16::new(5).unwrap()));
        assert_eq!(state.selected(), Some(dup_line_id));
        assert_eq!(state.selected_shape(), Some(&expected_line));
        assert!(matches!(
            state.selected_shape(),
            Some(Shape::Line {
                at: Pos { x: 12, y: 3 },
                ..
            })
        ));
        assert_eq!(
            state.session.diagram().shapes().last().map(|(id, _)| id),
            Some(dup_line_id)
        );
    }

    #[test]
    fn duplicate_selected_offsets_detached_connector_and_rejects_attached_connector() {
        let text = r#"{
            "next_id": 4,
            "shapes": [
                { "kind": "box", "id": 1, "at": { "x": 1, "y": 1 }, "size": { "width": 6, "height": 3 }, "stroke": "light" },
                { "kind": "connector", "id": 2,
                  "from": { "at": { "kind": "reference", "shape": 1, "anchor": "right", "offset": { "dx": 0, "dy": 0 }, "out": 0 }, "terminal": { "kind": "arm" } },
                  "to": { "at": { "kind": "point", "x": 10, "y": 3 }, "leaving": "left", "terminal": { "kind": "symbol", "style": "solid" } },
                  "stroke": "double" },
                { "kind": "connector", "id": 3,
                  "from": { "at": { "kind": "point", "x": 2, "y": 5 }, "leaving": "right", "terminal": { "kind": "symbol", "style": "outline" } },
                  "to": { "at": { "kind": "point", "x": 9, "y": 8 }, "leaving": "left", "terminal": { "kind": "symbol", "style": "solid" } },
                  "stroke": "double" }
            ]
        }"#;
        let mut state = a_diagram_over(text);

        let attached_conn_id = ShapeId::new(NonZeroU16::new(2).unwrap());
        let detached_conn_id = ShapeId::new(NonZeroU16::new(3).unwrap());

        // Attached connector (#2) is rejected without mutating the session or selection.
        state.select(Some(attached_conn_id));
        let count_before = state.session.diagram().shape_count();
        assert_eq!(
            state.duplicate_selected(),
            DuplicateOutcome::AttachedConnector
        );
        assert_eq!(state.session.diagram().shape_count(), count_before);
        assert_eq!(state.selected(), Some(attached_conn_id));

        // Detached connector (#3 -> #4): both endpoints displaced by (+2, +1), terminals kept.
        state.select(Some(detached_conn_id));
        let expected_conn = state
            .selected_shape()
            .unwrap()
            .displaced_by(DUPLICATE_OFFSET);
        let DuplicateOutcome::Duplicated(dup_conn_id) = state.duplicate_selected() else {
            panic!("expected detached connector to duplicate");
        };
        assert_eq!(dup_conn_id, ShapeId::new(NonZeroU16::new(4).unwrap()));
        assert_eq!(state.selected(), Some(dup_conn_id));
        assert_eq!(state.selected_shape(), Some(&expected_conn));
        assert!(matches!(
            state.selected_shape(),
            Some(Shape::Connector {
                from: Endpoint {
                    at: EndpointAt::Absolute {
                        at: Pos { x: 4, y: 6 },
                        leaving: Direction::Right,
                    },
                    ..
                },
                to: Endpoint {
                    at: EndpointAt::Absolute {
                        at: Pos { x: 11, y: 9 },
                        leaving: Direction::Left,
                    },
                    ..
                },
                ..
            })
        ));
        assert_eq!(
            state.session.diagram().shapes().last().map(|(id, _)| id),
            Some(dup_conn_id)
        );
    }

    #[test]
    fn duplicate_selected_saturates_at_i16_max_coordinates() {
        let mut state = DiagramState::new(Session::new(monospace_diagram::Diagram::new()));
        let id = state.add_shape(Shape::Box {
            at: Pos {
                x: i16::MAX - 1,
                y: i16::MAX,
            },
            size: Size {
                width: 4,
                height: 3,
            },
            stroke: Stroke::from("light"),
            fill: None,
            text: None,
        });
        assert_eq!(state.selected(), Some(id));

        let DuplicateOutcome::Duplicated(dup_id) = state.duplicate_selected() else {
            panic!("expected box at boundary to duplicate");
        };
        assert_eq!(state.selected(), Some(dup_id));
        assert!(matches!(
            state.selected_shape(),
            Some(Shape::Box {
                at: Pos {
                    x: i16::MAX,
                    y: i16::MAX,
                },
                ..
            })
        ));
    }

    /// The identity `n` names.
    fn shape_id(n: u16) -> ShapeId {
        ShapeId::new(NonZeroU16::new(n).expect("a test identity is not zero"))
    }

    /// **The set keeps its members in drawing order** (D1 of #378): an identity joins where the
    /// diagram draws it rather than where it was toggled, so the two readers agree on one order.
    #[test]
    fn the_selection_keeps_its_members_in_drawing_order() {
        let mut state = a_diagram_over(THE_EXAMPLE);

        assert!(state.toggle_selected(shape_id(3)));
        assert!(state.toggle_selected(shape_id(1)));
        assert!(state.toggle_selected(shape_id(2)));

        assert_eq!(
            state.selected_ids(),
            vec![shape_id(1), shape_id(2), shape_id(3)],
            "the members are not in drawing order"
        );
    }

    /// **`selected()` answers `None` for a set of several** (D1 of #378): every single-figure
    /// consumer reads it, so a multi-selection cannot act on its first member by accident.
    #[test]
    fn selected_answers_none_for_more_than_one_member() {
        let mut state = a_diagram_over(THE_EXAMPLE);

        assert!(state.toggle_selected(shape_id(1)));
        assert_eq!(state.selected(), Some(shape_id(1)), "one member is not one");

        assert!(state.toggle_selected(shape_id(2)));
        assert_eq!(state.selected(), None, "a set of two answered one identity");
        assert_eq!(state.selected_entry(), None);
        assert_eq!(state.selected_shape(), None);
    }

    /// **A plain click replaces the set** (rule 1 of #378) and **`Ctrl` plus a click removes a
    /// member** (rule 3), with removing the last one clearing the selection.
    #[test]
    fn toggle_selected_removes_a_member_and_the_last_one_clears_the_selection() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        state.toggle_selected(shape_id(1));
        state.toggle_selected(shape_id(2));

        assert!(state.toggle_selected(shape_id(1)));
        assert_eq!(state.selected_ids(), vec![shape_id(2)]);
        assert_eq!(state.selected(), Some(shape_id(2)));

        assert!(state.toggle_selected(shape_id(2)));
        assert_eq!(state.selected_ids(), Vec::new());
        assert_eq!(state.selected(), None);
    }

    /// **A plain click on a figure selects only that figure** (rule 1 of #378): the set is replaced
    /// whole, not added to.
    #[test]
    fn select_replaces_the_whole_set() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        state.toggle_selected(shape_id(1));
        state.toggle_selected(shape_id(2));

        assert!(state.select(Some(shape_id(3))));
        assert_eq!(state.selected_ids(), vec![shape_id(3)]);
    }

    /// **A change to the set ends any active sub-mode** (rule 3 of #378): the sub-mode belonged to
    /// the figure whose membership changed.
    #[test]
    fn toggle_selected_ends_an_active_sub_mode() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        state.toggle_selected(shape_id(1));
        state.set_sub_mode(Some(SubMode::StrokeSelect));

        assert!(state.toggle_selected(shape_id(2)));
        assert_eq!(state.sub_mode(), None);

        state.set_sub_mode(Some(SubMode::StrokeSelect));
        assert!(state.toggle_selected(shape_id(2)));
        assert_eq!(state.sub_mode(), None);
    }

    /// **A command drops only the member it removed** (rule 10 of #378): the figures still in the
    /// diagram stay selected, and no member left clears the set.
    #[test]
    fn a_command_drops_only_the_member_it_removed() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        state.toggle_selected(shape_id(1));
        state.toggle_selected(shape_id(2));

        state.perform(Command::Remove { id: shape_id(1) });
        assert_eq!(
            state.selected_ids(),
            vec![shape_id(2)],
            "the removal dropped a member that is still drawn"
        );

        state.perform(Command::Remove { id: shape_id(2) });
        assert_eq!(
            state.selected_ids(),
            Vec::new(),
            "the last member stayed selected after its figure went"
        );
    }

    /// **Adding and duplicating select only the new figure** (rule 11 of #378): the set is
    /// replaced, not extended.
    #[test]
    fn creating_and_duplicating_select_only_the_new_figure() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        state.toggle_selected(shape_id(1));
        state.toggle_selected(shape_id(2));

        state.redraw(EXAMPLE_REGION, EXAMPLE_INTERIOR);
        let created = state.create_box();
        assert_eq!(
            state.selected_ids(),
            vec![created],
            "creating a figure kept the set it was made in"
        );

        state.select(Some(shape_id(1)));
        let DuplicateOutcome::Duplicated(duplicated) = state.duplicate_selected() else {
            panic!("the one member is one");
        };
        assert_eq!(
            state.selected_ids(),
            vec![duplicated],
            "duplicating kept the set it was made in"
        );
    }

    /// **A walk collapses the set to the figure the step touched** (rule 9 of #378): undo and redo
    /// leave one member, or none when the figure is gone.
    #[test]
    fn undo_and_redo_collapse_the_set_to_the_affected_figure() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        state.toggle_selected(shape_id(1));
        state.toggle_selected(shape_id(2));
        state.perform(Command::Move {
            id: shape_id(1),
            by: (1, 0).into(),
        });

        state.undo();
        assert_eq!(state.selected_ids(), vec![shape_id(1)]);

        state.toggle_selected(shape_id(3));
        assert_eq!(state.selected_ids(), vec![shape_id(1), shape_id(3)]);

        state.redo();
        assert_eq!(state.selected_ids(), vec![shape_id(1)]);
    }

    /// **`select_next` and `select_previous` collapse a multi-selection to the ends**: because
    /// `selected()` answers `None` for a set of several, cycling treats it like `IDLE` — forward
    /// lands on the back-most figure and backward on the front-most.
    #[test]
    fn select_next_and_select_previous_replace_a_multi_selection() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        state.toggle_selected(shape_id(1));
        state.toggle_selected(shape_id(2));

        assert!(state.select_next());
        assert_eq!(state.selected_ids(), vec![shape_id(1)]);

        state.toggle_selected(shape_id(2));
        assert!(state.select_previous());
        assert_eq!(state.selected_ids(), vec![shape_id(3)]);
    }

    /// **Rule 8 of #478**: walking across an `Affected::Whole` step clears selection, drops any
    /// active sub-mode, and preserves the view; `Affected::One` selects its figure if present and
    /// nothing otherwise; walking at a boundary leaves selection and sub-mode alone.
    #[test]
    fn walking_a_whole_step_clears_selection_drops_sub_mode_and_preserves_view() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        let scrolled = Pos { x: 3, y: 2 };
        state.origin = scrolled;

        // Record a single-target move, then an add, then a clear so we can walk across One and
        // Whole in both directions.
        state.perform(Command::Move {
            id: shape_id(1),
            by: (1, 0).into(),
        });
        let added = state.create_box();
        state.perform(Command::Clear);

        // At newest boundary: redo does nothing and leaves state untouched.
        state.redo();
        assert_eq!(state.origin(), scrolled);
        assert_eq!(state.selected_ids(), Vec::new());

        // Undo across Clear (Whole): restores figures, leaves selection empty, preserves view.
        state.undo();
        assert_eq!(state.selected_ids(), Vec::new());
        assert_eq!(state.sub_mode(), None);
        assert_eq!(state.origin(), scrolled);

        // Select a figure and enter a sub-mode, then redo across Clear (Whole):
        // selection clears, sub-mode drops, view is preserved.
        state.select(Some(shape_id(1)));
        state.set_sub_mode(Some(SubMode::StrokeSelect));
        state.redo();
        assert_eq!(state.selected_ids(), Vec::new());
        assert_eq!(state.sub_mode(), None);
        assert_eq!(state.origin(), scrolled);

        // Walk back across Clear, then across Add (One, absent afterwards): selects nothing,
        // drops sub-mode, preserves view.
        state.undo();
        state.select(Some(added));
        state.set_sub_mode(Some(SubMode::StrokeSelect));
        state.undo();
        assert_eq!(state.selected_ids(), Vec::new());
        assert_eq!(state.sub_mode(), None);
        assert_eq!(state.origin(), scrolled);

        // Walk back across Move (One, present): selects figure 1, drops sub-mode, preserves view.
        state.select(Some(shape_id(2)));
        state.set_sub_mode(Some(SubMode::StrokeSelect));
        state.undo();
        assert_eq!(state.selected_ids(), vec![shape_id(1)]);
        assert_eq!(state.sub_mode(), None);
        assert_eq!(state.origin(), scrolled);

        // At oldest boundary: undo does nothing, leaving selection and active sub-mode intact.
        state.set_sub_mode(Some(SubMode::StrokeSelect));
        state.undo();
        assert_eq!(state.selected_ids(), vec![shape_id(1)]);
        assert_eq!(state.sub_mode(), Some(SubMode::StrokeSelect));
        assert_eq!(state.origin(), scrolled);
    }

    /// **Rule 7 of #473**: walking across an `Import` step (even importing a single figure) crosses
    /// `Affected::Whole`, clearing selection, dropping any active sub-mode, and preserving view.
    #[test]
    fn walking_an_import_step_clears_selection_drops_sub_mode_and_preserves_view() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        let scrolled = Pos { x: 4, y: 1 };
        state.origin = scrolled;

        let imported = monospace_diagram::Diagram::new()
            .add(Shape::Box {
                at: Pos { x: 10, y: 0 },
                size: Size {
                    width: 4,
                    height: 3,
                },
                stroke: Stroke::from("light"),
                fill: None,
                text: None,
            })
            .0;

        state.perform(Command::Import { diagram: imported });
        let before_undo_count = state.session().diagram().shape_count();
        assert_eq!(before_undo_count, 4);

        // Select an existing figure and open a sub-mode, then undo across Import (Whole).
        state.select(Some(shape_id(1)));
        state.set_sub_mode(Some(SubMode::StrokeSelect));
        state.undo();
        assert_eq!(state.session().diagram().shape_count(), 3);
        assert_eq!(state.selected_ids(), Vec::new());
        assert_eq!(state.sub_mode(), None);
        assert_eq!(state.origin(), scrolled);

        // Select a figure and open a sub-mode again, then redo across Import (Whole).
        state.select(Some(shape_id(2)));
        state.set_sub_mode(Some(SubMode::StrokeSelect));
        state.redo();
        assert_eq!(state.session().diagram().shape_count(), 4);
        assert_eq!(state.selected_ids(), Vec::new());
        assert_eq!(state.sub_mode(), None);
        assert_eq!(state.origin(), scrolled);
    }

    /// **`DiagramState::perform` surfaces `Applied`, `Noop`, and `Invalid` without touching the
    /// session, selection, or redo branch on `Noop` or `Invalid`.**
    #[test]
    fn perform_distinguishes_applied_noop_and_invalid() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        state.select(Some(shape_id(1)));
        state.set_sub_mode(Some(SubMode::StrokeSelect));

        // Move records a step and returns Applied.
        assert_eq!(
            state.perform(Command::Move {
                id: shape_id(1),
                by: (1, 0).into(),
            }),
            PerformResult::Applied
        );
        assert!(state.can_undo());

        // Undo so a redo branch exists, then re-select and open a sub-mode.
        state.undo();
        assert!(state.can_redo());
        state.select(Some(shape_id(1)));
        state.set_sub_mode(Some(SubMode::StrokeSelect));

        // Zero-delta move is a Noop: redo branch, selection, and sub-mode survive.
        assert_eq!(
            state.perform(Command::Move {
                id: shape_id(1),
                by: (0, 0).into(),
            }),
            PerformResult::Noop
        );
        assert!(state.can_redo());
        assert_eq!(state.selected_ids(), vec![shape_id(1)]);
        assert_eq!(state.sub_mode(), Some(SubMode::StrokeSelect));

        // Unknown shape id is Invalid: redo branch, selection, and sub-mode survive.
        let missing = shape_id(99);
        assert_eq!(
            state.perform(Command::Remove { id: missing }),
            PerformResult::Invalid(CommandError::ShapeNotFound(missing))
        );
        assert!(state.can_redo());
        assert_eq!(state.selected_ids(), vec![shape_id(1)]);
        assert_eq!(state.sub_mode(), Some(SubMode::StrokeSelect));
    }

    /// **`Affected::Whole` in `perform` clears selection and active sub-mode even when prior
    /// shape identities remain in the diagram (e.g. `Command::Import`).**
    #[test]
    fn perform_whole_clears_selection_and_sub_mode_even_when_shapes_remain() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        state.select(Some(shape_id(1)));
        state.set_sub_mode(Some(SubMode::StrokeSelect));

        let imported = monospace_diagram::Diagram::new()
            .add(Shape::Box {
                at: Pos { x: 10, y: 0 },
                size: Size {
                    width: 4,
                    height: 3,
                },
                stroke: Stroke::from("light"),
                fill: None,
                text: None,
            })
            .0;

        assert_eq!(
            state.perform(Command::Import { diagram: imported }),
            PerformResult::Applied
        );
        assert!(
            state.session().diagram().get(shape_id(1)).is_some(),
            "prior shape still exists in the diagram"
        );
        assert_eq!(
            state.selected_ids(),
            Vec::new(),
            "Affected::Whole must clear selection even when prior shapes remain"
        );
        assert_eq!(
            state.sub_mode(),
            None,
            "Affected::Whole must drop active sub-mode"
        );
    }

    #[test]
    fn redraw_renders_the_diagram_once_and_synchronizes_scrollbars() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        let before = state.draw_calls.get();
        state.redraw(EXAMPLE_REGION, EXAMPLE_INTERIOR);

        assert_eq!(
            state.draw_calls.get() - before,
            1,
            "redraw must render the diagram once per frame, not twice"
        );
        assert_eq!(
            state.footprint(),
            Some(Footprint {
                min: Pos { x: 0, y: 0 },
                max: Pos { x: 11, y: 4 },
            })
        );
        assert_eq!(state.hscroll.max_offset(), 7);
        assert_eq!(state.vscroll.max_offset(), 2);
    }

    #[test]
    fn center_on_footprint_guards_zero_viewport_and_centers_non_empty_viewport() {
        // Guard: before first frame (0×0 interior), center_on_footprint does nothing.
        let mut unframed = a_diagram_over(A_BOX);
        assert_eq!(unframed.origin(), Pos { x: 0, y: 0 });
        assert!(
            !unframed.center_on_footprint(),
            "0×0 viewport must guard against centering"
        );
        assert_eq!(unframed.origin(), Pos { x: 0, y: 0 });

        // Guard: explicit 0×0 redraw also refuses centering and preserves panned origin.
        unframed.pan_by(5, 3);
        unframed.redraw(Rect::new(0, 0, 2, 2), Rect::new(1, 1, 0, 0));
        assert!(!unframed.center_on_footprint());
        assert_eq!(unframed.origin(), Pos { x: 5, y: 3 });

        // Non-empty viewport: small box [2..=5, 1..=3] centered in 20×10 -> (-6, -2).
        let mut state = a_diagram_over(A_BOX);
        state.redraw(Rect::new(0, 0, 22, 12), Rect::new(1, 1, 20, 10));
        assert!(state.center_on_footprint());
        assert_eq!(state.origin(), Pos { x: -6, y: -2 });
        assert!(!state.center_on_footprint());
        // Scrollbars are synchronized immediately without waiting for redraw.
        assert_eq!(state.hscroll.max_offset(), 6);
        assert_eq!(state.hscroll.offset(), 0);
        assert_eq!(state.vscroll.max_offset(), 2);
        assert_eq!(state.vscroll.offset(), 0);

        // Empty diagram: resets panned origin to (0, 0).
        let mut empty = DiagramState::new(Session::new(monospace_diagram::Diagram::new()));
        empty.redraw(Rect::new(0, 0, 22, 12), Rect::new(1, 1, 20, 10));
        assert!(empty.pan_by(-8, 4));
        assert!(empty.center_on_footprint());
        assert_eq!(empty.origin(), Pos { x: 0, y: 0 });
        assert!(!empty.center_on_footprint());
    }

    #[test]
    fn scrolled_updates_only_the_received_axis_and_keeps_bars_synchronized() {
        let mut state = a_diagram_over(THE_EXAMPLE);
        state.redraw(EXAMPLE_REGION, EXAMPLE_INTERIOR);

        // Pan freely on X and Y; scrollbars synchronize immediately.
        assert!(state.pan_by(-4, 0));
        assert_eq!(state.origin(), Pos { x: -4, y: 0 });
        assert_eq!(state.hscroll.max_offset(), 11);
        assert_eq!(state.hscroll.offset(), 0);

        // Corrupt the horizontal bar's offset artificially to prove a vertical scroll never
        // reads or clobbers `origin.x`.
        state.hscroll.set_offset(9);
        assert!(matches!(
            state.scrolled(ScrollOutcome::Down(1)),
            Reply::Repaint
        ));
        assert_eq!(
            state.origin(),
            Pos { x: -4, y: 1 },
            "vertical scroll must not clobber origin.x"
        );
        // After scrolled(), both bars are resynchronized with (-4, 1).
        assert_eq!(state.hscroll.offset(), 0);
        assert_eq!(state.vscroll.offset(), 1);

        // Corrupt the vertical bar's offset artificially to prove a horizontal scroll never
        // reads or clobbers `origin.y`.
        state.vscroll.set_offset(0);
        assert!(matches!(
            state.scrolled(ScrollOutcome::Right(2)),
            Reply::Repaint
        ));
        assert_eq!(
            state.origin(),
            Pos { x: -2, y: 1 },
            "horizontal scroll must not clobber origin.y"
        );
        assert_eq!(state.hscroll.offset(), 0);
        assert_eq!(state.vscroll.offset(), 1);
    }

    #[test]
    fn ensure_bounds_visible_follows_move_resize_rotate_endpoint_create_and_duplicate() {
        // 1. Move past left/top edge shifts origin minimally into negative coordinates.
        let mut state = a_diagram_over(A_BOX);
        state.redraw(Rect::new(0, 0, 12, 7), Rect::new(1, 1, 10, 5));
        state.perform(Command::Move {
            id: shape_id(1),
            by: (-5, -3).into(),
        });
        assert_eq!(state.origin(), Pos { x: -3, y: -2 });
        assert_eq!(state.hscroll.max_offset(), 3);
        assert_eq!(state.vscroll.max_offset(), 2);

        // 2. Resize past right/bottom edge follows minimally.
        state.origin = Pos { x: 0, y: 0 };
        state.perform(Command::Move {
            id: shape_id(1),
            by: (10, 4).into(),
        });
        // Box is now at (7, 2) size 4×3 -> [7..=10, 2..=4] -> origin shifted to (1, 0).
        assert_eq!(state.origin(), Pos { x: 1, y: 0 });
        state.perform(Command::Resize {
            id: shape_id(1),
            by: (2, 2).into(),
        });
        // Box is now [7..=12, 2..=6] in 10×5 -> origin shifts to (3, 2).
        assert_eq!(state.origin(), Pos { x: 3, y: 2 });

        // 3. Rotate horizontal line near bottom edge into vertical line follows bottom edge.
        let line_json = r#"{
            "next_id": 2,
            "shapes": [ { "kind": "line", "id": 1, "at": { "x": 1, "y": 3 },
                          "len": 4, "orientation": "horizontal", "stroke": "light" } ]
        }"#;
        let mut line_state = a_diagram_over(line_json);
        line_state.redraw(Rect::new(0, 0, 12, 7), Rect::new(1, 1, 10, 5));
        line_state.perform(Command::RotateLine { id: shape_id(1) });
        // Vertical line at (1, 3) len 4 reaches y=6 in 10×5 viewport -> origin.y shifts to 2.
        assert_eq!(line_state.origin(), Pos { x: 0, y: 2 });

        // 4. MoveEndpoint past right edge follows the endpoint.
        let conn_json = r#"{
            "next_id": 2,
            "shapes": [ { "kind": "connector", "id": 1,
                          "from": { "at": { "kind": "point", "x": 1, "y": 1 },
                                    "leaving": "right", "terminal": { "kind": "arm" } },
                          "to": { "at": { "kind": "point", "x": 8, "y": 1 },
                                  "leaving": "left", "terminal": { "kind": "arm" } },
                          "stroke": "light" } ]
        }"#;
        let mut conn_state = a_diagram_over(conn_json);
        conn_state.redraw(Rect::new(0, 0, 12, 7), Rect::new(1, 1, 10, 5));
        conn_state.perform(Command::MoveEndpoint {
            id: shape_id(1),
            end: End::To,
            by: (4, 0).into(),
            out: 0,
        });
        // `to` moved to x=12 in 10×5 viewport -> origin.x shifts to 3.
        assert_eq!(conn_state.origin(), Pos { x: 3, y: 0 });

        // 5. Duplicate near viewport right/bottom edge shifts origin to keep duplicate visible.
        let near_edge = r#"{
            "next_id": 2,
            "shapes": [ { "kind": "box", "id": 1, "at": { "x": 6, "y": 2 },
                          "size": { "width": 4, "height": 3 }, "stroke": "light" } ]
        }"#;
        let mut dup_state = a_diagram_over(near_edge);
        dup_state.redraw(Rect::new(0, 0, 12, 7), Rect::new(1, 1, 10, 5));
        dup_state.select(Some(shape_id(1)));
        assert!(matches!(
            dup_state.duplicate_selected(),
            DuplicateOutcome::Duplicated(_)
        ));
        // Duplicate is at (8, 3) size 4×3 -> [8..=11, 3..=5] in 10×5 -> origin shifts to (2, 1).
        assert_eq!(dup_state.origin(), Pos { x: 2, y: 1 });

        // 6. Creating a box in a tiny 5×5 viewport whose center places it past the edge auto-follows.
        let mut create_state = DiagramState::new(Session::new(monospace_diagram::Diagram::new()));
        create_state.redraw(Rect::new(0, 0, 7, 7), Rect::new(1, 1, 5, 5));
        create_state.create_box();
        // Box 5×5 at center (2, 2) covers [2..=6, 2..=6] in 5×5 -> origin shifts to (2, 2).
        assert_eq!(create_state.origin(), Pos { x: 2, y: 2 });
    }

    #[test]
    fn scrollbars_collapse_when_content_and_viewport_fit_first_screen_and_expand_when_panned() {
        let mut state = a_diagram_over(A_BOX);
        let region = Rect::new(0, 0, 20, 8);
        let interior = Rect::new(1, 1, 18, 6);
        state.redraw(region, interior);
        assert_eq!(state.hscroll.max_offset(), 0);
        assert_eq!(state.vscroll.max_offset(), 0);

        // Panning into negative coordinates activates scrollbars immediately.
        assert!(state.pan_by(-2, -1));
        assert_eq!(state.hscroll.max_offset(), 2);
        assert_eq!(state.vscroll.max_offset(), 1);
        state.redraw(region, interior);
        assert_eq!(state.hscroll.max_offset(), 2);
        assert_eq!(state.vscroll.max_offset(), 1);

        // Panning back to (0, 0) collapses both scrollbars again.
        assert!(state.pan_by(2, 1));
        assert_eq!(state.hscroll.max_offset(), 0);
        assert_eq!(state.vscroll.max_offset(), 0);
        state.redraw(region, interior);
        assert_eq!(state.hscroll.max_offset(), 0);
        assert_eq!(state.vscroll.max_offset(), 0);
    }
}
