//! A diagram's own figures: a closed set of kinds, each holding every position and parameter the
//! core shape it constructs takes. See [`docs/diagram-model.md`](../../../docs/diagram-model.md).
//!
//! The set is closed on purpose, because every question this layer exists to answer is a question
//! about which kind a shape is and a closed set is the only one of the three ways of holding them
//! where the compiler answers it. A diagram's shape is therefore a value of this crate's own type —
//! an identity, a position that may be a reference, and the parameters of its figure — which is the
//! opposite of a core shape in every one of those respects: a core shape is a value with no
//! identity, no lifecycle and no mutable state, which draws itself and answers nothing else about
//! itself. The two are not the same concept and are not made to share one, so the core learns
//! nothing about diagrams and its public API is not widened for a layer it does not know about.

use monospace_core::Shape as _;
use monospace_core::{
    BoxShape, Connector, Direction, Glyph, Line, Orientation, Pos, Size, Stroke, Surface, Terminal,
    Text, TextShape,
};

use crate::position::{flat_size, side_centre};
use crate::{Anchor, Delta, Diagram, Position, Reference, ShapeId};

/// Which endpoint of a connector an operation targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The starting endpoint (`from`).
    From,
    /// The ending endpoint (`to`).
    To,
}

/// Where a connector endpoint stands and which way it leaves.
///
/// An endpoint is either an absolute point on the canvas (which states its own leaving direction)
/// or a reference to a side of another figure (where the leaving direction is derived from that
/// side's anchor).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndpointAt {
    /// A free point on the canvas and the direction the connector leaves it in.
    Absolute {
        /// The point on the canvas where the endpoint stands.
        at: Pos,
        /// The direction the connector leaves this endpoint in.
        leaving: Direction,
    },
    /// Another figure and one of its four sides; the leaving direction is `reference.anchor.leaving()`.
    Reference(Reference),
}

impl EndpointAt {
    /// The position this endpoint stands at.
    #[must_use]
    pub const fn position(self) -> Position {
        match self {
            Self::Absolute { at, .. } => Position::Absolute(at),
            Self::Reference(reference) => Position::Reference(reference),
        }
    }

    /// Which way a connector leaves when starting from this endpoint.
    #[must_use]
    pub const fn leaving(self) -> Direction {
        match self {
            Self::Absolute { leaving, .. } => leaving,
            Self::Reference(reference) => reference.anchor.leaving(),
        }
    }

    /// The effective outward cell count for this endpoint position given its terminal.
    ///
    /// Non-arm terminals (`Symbol`, `Glyph`) attached to a reference stand one cell outward by default
    /// (`reference.out + 1`), whereas `Arm` terminals stand directly on the border cell (`reference.out + 0`)
    /// to compose into junctions. Absolute endpoints have no anchor to offset from and return 0.
    #[must_use]
    pub(crate) fn effective_out(self, terminal: &Terminal) -> i16 {
        match self {
            Self::Absolute { .. } => 0,
            Self::Reference(reference) => {
                let base = i16::from(*terminal != Terminal::Arm);
                reference.out.saturating_add(base)
            }
        }
    }

    /// This endpoint, moved by `by`, changing nothing else.
    ///
    /// **Only a fixed endpoint moves.** An [`Absolute`](Self::Absolute) endpoint owns its point on
    /// the canvas, so the point takes the delta and the leaving direction comes back as it went in.
    ///
    /// An [`Reference`](Self::Reference) endpoint owns nothing: it names a figure and a side, and
    /// its `offset` and `out` describe the gap the author left between that side and the connector.
    /// A displacement of the connector did not move the figure the endpoint hangs from, so the
    /// endpoint stays where it is and comes back **equal** — same figure, same anchor, same
    /// `offset`, same `out`, same terminal. The connector stretches rather than sliding off the
    /// figure. Displacing **that** figure is what carries the endpoint, because resolution is
    /// dynamic and the side it is measured from moved with it.
    #[must_use]
    pub(crate) fn displaced_by(self, by: Delta) -> Self {
        match self {
            Self::Absolute { at, leaving } => Self::Absolute {
                at: by.apply(at),
                leaving,
            },
            Self::Reference(reference) => Self::Reference(reference),
        }
    }
}

/// One endpoint of a connector: where it stands (and leaves) and its terminal.
///
/// Mirrors `monospace_core::Endpoint` rather than reusing it, so that a later change to how an
/// endpoint is anchored stays inside this crate. The terminal is the core's own type and this crate
/// re-exports nothing: a caller takes it from `monospace_core`, exactly as it already takes the
/// `Pos`, `Direction` and `Glyph` the other two fields hold.
///
/// `at` is an [`EndpointAt`] rather than a `Pos`: an absolute point states its leaving direction,
/// while an attached endpoint derives its leaving direction from the anchor it hangs from.
///
/// `PartialEq` and `Eq` are here for [`Shape`]'s sake rather than this struct's own: a derive does
/// not reach through a field, and `Shape::Connector` holds one of these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// The endpoint's placement and leaving direction. The terminal occupies this position itself.
    pub at: EndpointAt,
    /// What this endpoint contributes to the cell at `at`.
    pub terminal: Terminal,
}

impl Endpoint {
    /// An endpoint at an absolute point on the canvas, leaving in `leaving`.
    #[must_use]
    pub const fn absolute(at: Pos, leaving: Direction, terminal: Terminal) -> Self {
        Self {
            at: EndpointAt::Absolute { at, leaving },
            terminal,
        }
    }

    /// An endpoint hanging from `reference`, leaving in the direction of `reference.anchor`.
    #[must_use]
    pub const fn reference(reference: Reference, terminal: Terminal) -> Self {
        Self {
            at: EndpointAt::Reference(reference),
            terminal,
        }
    }

    /// The position this endpoint stands at.
    #[must_use]
    pub const fn position(&self) -> Position {
        self.at.position()
    }

    /// The direction the connector leaves this endpoint in.
    #[must_use]
    pub const fn leaving(&self) -> Direction {
        self.at.leaving()
    }

    /// The effective outward cell count for this endpoint.
    #[must_use]
    pub fn effective_out(&self) -> i16 {
        self.at.effective_out(&self.terminal)
    }

    /// Where this endpoint stands now in `diagram`, taking its `terminal` into account,
    /// or `None` when it does not resolve.
    #[must_use]
    pub fn resolve(&self, diagram: &Diagram) -> Option<Pos> {
        self.resolve_geometry(diagram)
            .map(|resolved| resolved.terminal_cell)
    }

    /// This endpoint resolved to absolute cells against `diagram`, or `None` when it does not
    /// resolve.
    ///
    /// The `terminal_cell` is where the terminal stands, including the reference's `offset` and
    /// `effective_out` (see [`Endpoint::effective_out`]), while `anchor_cell` is the base cell of
    /// the anchor on the target figure, without either gap. An `Absolute` endpoint stands on its
    /// own point and has no anchor cell. A reference to a missing figure or to a connector does
    /// not resolve and answers `None`, the same answer [`Endpoint::resolve`] gives.
    #[must_use]
    pub fn resolve_geometry(&self, diagram: &Diagram) -> Option<ResolvedEndpoint> {
        match self.at {
            EndpointAt::Absolute { at, leaving } => Some(ResolvedEndpoint {
                terminal_cell: at,
                anchor_cell: None,
                leaving,
            }),
            EndpointAt::Reference(reference) => {
                let anchor_cell = diagram.get(reference.id)?.anchor(reference.anchor)?;
                let terminal_cell = reference
                    .offset
                    .grow(reference.anchor.outward(self.effective_out()))
                    .apply(anchor_cell);

                Some(ResolvedEndpoint {
                    terminal_cell,
                    anchor_cell: Some(anchor_cell),
                    leaving: reference.anchor.leaving(),
                })
            }
        }
    }

    /// An endpoint's position, frozen against a removal of the shape `id` names, or `None` when there
    /// is nothing here to freeze.
    pub(crate) fn frozen_position(&self, id: ShapeId, diagram: &Diagram) -> Option<EndpointAt> {
        match self.at {
            EndpointAt::Reference(reference) if reference.id == id => {
                self.resolve(diagram).map(|at| EndpointAt::Absolute {
                    at,
                    leaving: reference.anchor.leaving(),
                })
            }
            _ => None,
        }
    }
}

/// The four cardinal anchors of a figure occupying `at` with box extent `size`, in canonical
/// `[Top, Right, Bottom, Left]` order, each paired with the leaving direction of its own side.
pub(crate) fn cardinal_anchors(at: Pos, size: Size) -> [ResolvedAnchor; 4] {
    [Anchor::Top, Anchor::Right, Anchor::Bottom, Anchor::Left].map(|anchor| ResolvedAnchor {
        anchor,
        cell: side_centre(at, size, anchor),
        leaving: anchor.leaving(),
    })
}

/// One of a figure's four side centers resolved to an absolute cell, with the direction a
/// connector hanging from it leaves in.
///
/// The four anchors of a figure are always reported in the canonical order `[Top, Right, Bottom,
/// Left]`, and `leaving` is [`Anchor::leaving`] for `anchor`, so a caller never derives one from
/// the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedAnchor {
    /// Which side of the figure this anchor names.
    pub anchor: Anchor,
    /// The absolute cell at the centre of that side.
    pub cell: Pos,
    /// The direction a connector hanging from this side leaves in.
    pub leaving: Direction,
}

/// A connector endpoint resolved to absolute cells against a diagram.
///
/// `terminal_cell` is where the terminal stands — the base anchor cell plus the reference's
/// `offset` and `effective_out` — while `anchor_cell` is the base anchor cell on the target figure
/// without either gap, and is `None` for an absolute endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedEndpoint {
    /// The cell where the terminal stands, including `offset` and `effective_out`.
    pub terminal_cell: Pos,
    /// The base anchor cell on the target figure, or `None` for an `Absolute` endpoint.
    pub anchor_cell: Option<Pos>,
    /// The direction the connector leaves this endpoint in.
    pub leaving: Direction,
}

/// The resolved geometry of one figure in a diagram.
///
/// Produced by [`Diagram::geometry`](crate::Diagram::geometry) in drawing order (back to front,
/// the same order as [`Diagram::shapes`](crate::Diagram::shapes)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeGeometry {
    /// A box, with its position, size and four resolved side centers.
    Box {
        /// The figure's identity in the diagram.
        id: ShapeId,
        /// The box's top-left corner.
        at: Pos,
        /// The box's width and height, in cells.
        size: Size,
        /// The four side centers, in `[Top, Right, Bottom, Left]` order.
        anchors: [ResolvedAnchor; 4],
    },
    /// A line, with its position, flat-box size and four resolved side centers.
    Line {
        /// The figure's identity in the diagram.
        id: ShapeId,
        /// The position of the line's first cell.
        at: Pos,
        /// The line's extent as a box: exactly `flat_size(len, orientation)`.
        size: Size,
        /// Whether the line runs along a row or a column.
        orientation: Orientation,
        /// The four side centers, in `[Top, Right, Bottom, Left]` order.
        anchors: [ResolvedAnchor; 4],
    },
    /// A connector, with each endpoint resolved or `None` when its reference does not resolve.
    Connector {
        /// The figure's identity in the diagram.
        id: ShapeId,
        /// The starting endpoint, or `None` when its reference does not resolve.
        from: Option<ResolvedEndpoint>,
        /// The ending endpoint, or `None` when its reference does not resolve.
        to: Option<ResolvedEndpoint>,
    },
}

/// A figure a diagram can hold: one of a closed set of kinds, each carrying every position and
/// parameter the core shape it constructs takes.
///
/// `Clone` and `PartialEq` are what let a caller compare what a diagram hands back with what it
/// added, and what let a figure displaced by nothing at all come back equal to itself. Every leaf
/// type this enum holds already supported them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape {
    /// A box: a position, a size, a stroke, an optional fill and an optional text.
    Box {
        /// The box's top-left corner.
        at: Pos,
        /// The box's width and height, in cells.
        size: Size,
        /// The stroke every cell this box writes is drawn in.
        stroke: Stroke,
        /// The glyph that fills the interior, or `None` for no fill at all.
        fill: Option<Glyph>,
        /// The block centred in the interior, or `None` for no text at all.
        text: Option<Text>,
    },
    /// A line: a position, a length, an orientation and a stroke.
    Line {
        /// The position of the line's first cell.
        at: Pos,
        /// How many cells the line occupies. Any value is accepted, including 0.
        len: u16,
        /// Whether the line runs along a row or a column.
        orientation: Orientation,
        /// The stroke every cell this line writes is drawn in.
        stroke: Stroke,
    },
    /// A connector: two endpoints and a stroke.
    Connector {
        /// One endpoint of the connector.
        from: Endpoint,
        /// The other endpoint of the connector.
        to: Endpoint,
        /// The stroke the route between the two endpoints is drawn in.
        stroke: Stroke,
    },
}

impl Shape {
    /// The middle of one of this figure's four sides, or `None` when its kind answers no anchor at
    /// all.
    ///
    /// A `Box` answers all four from its own `at` and `size`, a `Line` answers all four as a box one
    /// cell thick, and a `Connector` answers none of them. `None` is the ordinary answer rather
    /// than a failure: a connector composes two positions and belongs to neither, so a reference to
    /// one resolves to nothing, which is what keeps a chain of references one link long and makes
    /// a cycle impossible to build.
    ///
    /// It is the same query [`Endpoint::resolve`] resolves through, so a caller asking where a
    /// side stands gets the cell the drawing hangs from rather than a second derivation of it.
    #[must_use]
    pub fn anchor(&self, anchor: Anchor) -> Option<Pos> {
        let (at, size) = self.anchor_bounds()?;
        Some(side_centre(at, size, anchor))
    }

    /// The figure's position and the box extent its anchors are measured on: a box's own `size`, a
    /// line's [`flat_size`] of its length and orientation, and `None` for a connector.
    fn anchor_bounds(&self) -> Option<(Pos, Size)> {
        match self {
            Self::Box { at, size, .. } => Some((*at, *size)),
            Self::Line {
                at,
                len,
                orientation,
                ..
            } => Some((*at, flat_size(*len, *orientation))),
            Self::Connector { .. } => None,
        }
    }

    /// The four side centers of this figure in `[Top, Right, Bottom, Left]` order, each paired with
    /// the direction a connector hanging from it leaves in, or `None` when the figure answers no
    /// anchor at all.
    ///
    /// A `Box` and a `Line` answer all four from the same extent [`Shape::anchor`] measures, and a
    /// `Connector` answers none, so this method and [`Shape::anchor`] cannot disagree about which
    /// kinds offer anchors.
    #[must_use]
    pub fn anchors(&self) -> Option<[ResolvedAnchor; 4]> {
        let (at, size) = self.anchor_bounds()?;
        Some(cardinal_anchors(at, size))
    }

    /// Converts this shape into the `monospace_core` shape it describes and draws it into
    /// `surface`, dropping no parameter.
    ///
    /// It takes the diagram it is drawn from because a connector's endpoints are positions and a
    /// position may be a reference, which only a diagram can resolve. The `Box` and `Line` arms
    /// ignore the argument: their `at` is still a point, so the model's restriction — only a
    /// connector's endpoint may name another figure — is a signature here rather than a rule
    /// enforced at run time.
    ///
    /// A connector whose endpoints do not both resolve is not drawn at all. Both are asked before
    /// anything is written, so an end that cannot be placed never leaves the other half of a
    /// connector on the picture, and every other shape draws exactly what it drew.
    pub(crate) fn draw(&self, surface: &mut impl Surface, diagram: &Diagram) {
        match self {
            Self::Box {
                at,
                size,
                stroke,
                fill,
                text,
            } => {
                BoxShape {
                    at: *at,
                    size: *size,
                    stroke: stroke.clone(),
                    fill: fill.clone(),
                }
                .draw(surface);

                if let Some(text) = text {
                    let (Some(x), Some(y)) = (at.x.checked_add(1), at.y.checked_add(1)) else {
                        return;
                    };
                    TextShape {
                        at: Pos { x, y },
                        area: Size {
                            width: size.width.saturating_sub(2),
                            height: size.height.saturating_sub(2),
                        },
                        text: text.clone(),
                    }
                    .draw(surface);
                }
            }
            Self::Line {
                at,
                len,
                orientation,
                stroke,
            } => Line {
                at: *at,
                len: *len,
                orientation: *orientation,
                stroke: stroke.clone(),
            }
            .draw(surface),
            Self::Connector { from, to, stroke } => {
                let (Some(from_at), Some(to_at)) = (from.resolve(diagram), to.resolve(diagram))
                else {
                    return;
                };
                Connector {
                    from: monospace_core::Endpoint {
                        at: from_at,
                        leaving: from.at.leaving(),
                        terminal: from.terminal.clone(),
                    },
                    to: monospace_core::Endpoint {
                        at: to_at,
                        leaving: to.at.leaving(),
                        terminal: to.terminal.clone(),
                    },
                    stroke: stroke.clone(),
                }
                .draw(surface);
            }
        }
    }

    /// Builds a new figure, this one moved by `by`, changing nothing.
    ///
    /// A `Box` and a `Line` move their own `at`. A `Connector` moves through **its endpoints**, and
    /// only a fixed one takes the delta: an [`EndpointAt::Absolute`] owns its point and moves by
    /// it, while an [`EndpointAt::Reference`] names a figure, a side and the author's gap from
    /// them, and comes back **equal**. A connector with one fixed and one attached endpoint
    /// therefore stretches; one with two attached endpoints comes back **equal to itself**, and
    /// `Session` records no step for it under #285; one with two fixed endpoints translates as a
    /// whole. Everything else is copied through, because a displacement is about where a figure
    /// stands and not about what it is.
    ///
    /// It takes `&self` and gives back a `Self` rather than consuming either, so it composes with
    /// `Diagram::get`, which borrows: `diagram.get(&id).map(|shape| shape.displaced_by(by))` is
    /// the whole read-and-displace step, and nothing is cloned at the call site. A delta of
    /// nothing gives back the same figure, which is what the widened derives are for.
    ///
    /// Displacing the figure a reference hangs from is the other direction and not the same rule:
    /// the side moves, so the endpoint is carried with it and the gap stays alone. The model's §4
    /// _Positions_ states both directions, and §9 _Changing a diagram_ points there.
    #[must_use]
    pub fn displaced_by(&self, by: Delta) -> Self {
        match self {
            Self::Box {
                at,
                size,
                stroke,
                fill,
                text,
            } => Self::Box {
                at: by.apply(*at),
                size: *size,
                stroke: stroke.clone(),
                fill: fill.clone(),
                text: text.clone(),
            },
            Self::Line {
                at,
                len,
                orientation,
                stroke,
            } => Self::Line {
                at: by.apply(*at),
                len: *len,
                orientation: *orientation,
                stroke: stroke.clone(),
            },
            Self::Connector { from, to, stroke } => Self::Connector {
                from: Endpoint {
                    at: from.at.displaced_by(by),
                    terminal: from.terminal.clone(),
                },
                to: Endpoint {
                    at: to.at.displaced_by(by),
                    terminal: to.terminal.clone(),
                },
                stroke: stroke.clone(),
            },
        }
    }

    /// This figure resized by `by`, along each screen axis.
    ///
    /// It takes `&self` and gives back a `Self` rather than consuming either, composing with
    /// `Diagram::get` in the same way [`Self::displaced_by`] does: `diagram.get(&id).map(|shape| shape.resized_by(by))`
    /// is the whole read-and-resize step.
    ///
    /// **A [`Box`](Self::Box) is resized**: its width changes by `by.dx` and its height by
    /// `by.dy`, clamped to `min(current, 2)..=u16::MAX`. A box does not shrink below **2×2**,
    /// the size under which a box draws nothing, while a box already below 2 in a dimension is not
    /// touched by shrinking in that dimension, and growing it by one is allowed. Its position,
    /// stroke, fill and text are preserved.
    ///
    /// **A [`Line`](Self::Line) is resized along its orientation**: its length changes by `by.dx`
    /// for a horizontal line and by `by.dy` for a vertical line, clamped to
    /// `min(current, 1)..=u16::MAX`. A line does not shrink below **1**, while a line already below
    /// 1 (length 0) is not touched by shrinking, and growing it by one is allowed. An orthogonal
    /// delta changes nothing. Its position, orientation and stroke are preserved.
    ///
    /// **A [`Connector`](Self::Connector) comes back equal**: its resize is out of scope and leaves
    /// it untouched.
    #[must_use]
    pub fn resized_by(&self, by: Delta) -> Self {
        match self {
            Self::Box {
                at,
                size,
                stroke,
                fill,
                text,
            } => Self::Box {
                at: *at,
                size: Size {
                    width: clamp_dimension(size.width, by.dx, 2),
                    height: clamp_dimension(size.height, by.dy, 2),
                },
                stroke: stroke.clone(),
                fill: fill.clone(),
                text: text.clone(),
            },
            Self::Line {
                at,
                len,
                orientation,
                stroke,
            } => {
                let delta = match orientation {
                    Orientation::Horizontal => by.dx,
                    Orientation::Vertical => by.dy,
                };
                Self::Line {
                    at: *at,
                    len: clamp_dimension(*len, delta, 1),
                    orientation: *orientation,
                    stroke: stroke.clone(),
                }
            }
            Self::Connector { .. } => self.clone(),
        }
    }

    /// Whether this figure can be resized.
    ///
    /// **A box and a line can be resized.** A connector has two endpoints and its resize is out of
    /// scope; `resized_by` leaves it unchanged. The predicate is here, beside that method,
    /// because the two are the same rule read from two sides.
    #[must_use]
    pub const fn can_resize(&self) -> bool {
        matches!(self, Self::Box { .. } | Self::Line { .. })
    }

    /// This figure drawn with `stroke`.
    ///
    /// It takes `&self` and gives back a `Self` rather than consuming either, composing with
    /// `Diagram::get` in the same way [`Self::displaced_by`] and [`Self::resized_by`] do:
    /// `diagram.get(&id).map(|shape| shape.with_stroke(stroke))` is the whole read-and-re-stroke
    /// step.
    ///
    /// **All three kinds of shape change their stroke**: a [`Box`](Self::Box), a
    /// [`Line`](Self::Line), and a [`Connector`](Self::Connector) each replace their `stroke` with
    /// `stroke`, leaving all other parameters unchanged.
    #[must_use]
    pub fn with_stroke(&self, stroke: Stroke) -> Self {
        match self {
            Self::Box {
                at,
                size,
                fill,
                text,
                ..
            } => Self::Box {
                at: *at,
                size: *size,
                stroke,
                fill: fill.clone(),
                text: text.clone(),
            },
            Self::Line {
                at,
                len,
                orientation,
                ..
            } => Self::Line {
                at: *at,
                len: *len,
                orientation: *orientation,
                stroke,
            },
            Self::Connector { from, to, .. } => Self::Connector {
                from: from.clone(),
                to: to.clone(),
                stroke,
            },
        }
    }

    /// This figure with `text` in its interior, or itself unchanged when it is not a box.
    ///
    /// **Only a box holds text.** A line has a length and a connector has two endpoints, and neither
    /// has an interior to put a block in; `with_text` leaves both unchanged, exactly as `resized_by`
    /// leaves a connector unchanged. The predicate and the mutation are the same rule read from two
    /// sides, which is why the two arms that cannot change are written out rather than filtered.
    ///
    /// **It takes `&self` and gives back a `Self`**, composing with `Diagram::get` the way
    /// [`Self::with_stroke`] does: `diagram.get(&id).map(|shape| shape.with_text(text))` is the whole
    /// read-and-re-text step.
    #[must_use]
    pub fn with_text(&self, text: Option<Text>) -> Self {
        match self {
            Self::Box {
                at,
                size,
                stroke,
                fill,
                ..
            } => Self::Box {
                at: *at,
                size: *size,
                stroke: stroke.clone(),
                fill: fill.clone(),
                text,
            },
            Self::Line { .. } | Self::Connector { .. } => self.clone(),
        }
    }

    /// This figure with its orientation toggled between horizontal and vertical, or itself
    /// unchanged when it is not a line.
    ///
    /// **Only a line has an orientation.** A box and a connector have no orientation to toggle;
    /// `with_rotated_orientation` leaves both unchanged, exactly as `with_text` leaves lines and
    /// connectors unchanged.
    ///
    /// **It pivots around the line's origin `at`**, preserving `at`, `len`, and `stroke`
    /// unchanged.
    ///
    /// **It takes `&self` and gives back a `Self`**, composing with `Diagram::get` the way
    /// [`Self::with_stroke`] does:
    /// `diagram.get(&id).map(Shape::with_rotated_orientation)` is the whole read-and-rotate step.
    #[must_use]
    pub fn with_rotated_orientation(&self) -> Self {
        match self {
            Self::Line {
                at,
                len,
                orientation,
                stroke,
            } => {
                let toggled = match orientation {
                    Orientation::Horizontal => Orientation::Vertical,
                    Orientation::Vertical => Orientation::Horizontal,
                };
                Self::Line {
                    at: *at,
                    len: *len,
                    orientation: toggled,
                    stroke: stroke.clone(),
                }
            }
            Self::Box { .. } | Self::Connector { .. } => self.clone(),
        }
    }

    /// This figure with `from.terminal` and `to.terminal` swapped, or itself unchanged when it is not
    /// a connector.
    ///
    /// **Only a connector holds terminals.** A box and a line have no endpoints to swap terminals
    /// between; `with_inverted_terminals` leaves both unchanged, exactly as `with_text` leaves lines
    /// and connectors unchanged.
    ///
    /// **It leaves `from.at` and `to.at` unchanged**, preserving anchor references, offsets, outward
    /// distances, and absolute positions while inverting semantic flow direction.
    ///
    /// **It takes `&self` and gives back a `Self`**, composing with `Diagram::get` the way
    /// [`Self::with_stroke`] does.
    #[must_use]
    pub fn with_inverted_terminals(&self) -> Self {
        match self {
            Self::Connector { from, to, stroke } => Self::Connector {
                from: Endpoint {
                    at: from.at,
                    terminal: to.terminal.clone(),
                },
                to: Endpoint {
                    at: to.at,
                    terminal: from.terminal.clone(),
                },
                stroke: stroke.clone(),
            },
            Self::Box { .. } | Self::Line { .. } => self.clone(),
        }
    }

    /// Produces a copy of `self` with the targeted [`End`] moved by `by` cells and standoff
    /// adjusted by `out`.
    ///
    /// Non-connector figures have no endpoints and come back unchanged.
    ///
    /// For a connector:
    /// - If the targeted endpoint is [`EndpointAt::Absolute`], its `at` is displaced by `by`, `out`
    ///   is ignored, and its leaving direction and terminal are preserved.
    /// - If the targeted endpoint is [`EndpointAt::Reference`], its `offset` is grown by `by` on
    ///   both axes and its standoff `out` is adjusted by `out` using saturating arithmetic.
    #[must_use]
    pub fn with_endpoint_moved(&self, end: End, by: Delta, out: i16) -> Self {
        let Self::Connector { from, to, stroke } = self else {
            return self.clone();
        };

        let move_endpoint = |ep: &Endpoint| -> Endpoint {
            match ep.at {
                EndpointAt::Absolute { at, leaving } => Endpoint {
                    at: EndpointAt::Absolute {
                        at: by.apply(at),
                        leaving,
                    },
                    terminal: ep.terminal.clone(),
                },
                EndpointAt::Reference(reference) => Endpoint {
                    at: EndpointAt::Reference(Reference {
                        id: reference.id,
                        anchor: reference.anchor,
                        offset: reference.offset.grow(by),
                        out: reference.out.saturating_add(out),
                    }),
                    terminal: ep.terminal.clone(),
                },
            }
        };

        match end {
            End::From => Self::Connector {
                from: move_endpoint(from),
                to: to.clone(),
                stroke: stroke.clone(),
            },
            End::To => Self::Connector {
                from: from.clone(),
                to: move_endpoint(to),
                stroke: stroke.clone(),
            },
        }
    }

    /// This figure with the offset and standoff `out` of the targeted endpoint reset to zero.
    ///
    /// Non-connector figures and connectors with an absolute targeted endpoint come back unchanged.
    /// When the targeted endpoint is an attached [`EndpointAt::Reference`], its `offset` is set to
    /// `Delta::ZERO` and its `out` is set to `0`, leaving all other parameters and the other endpoint
    /// untouched.
    #[must_use]
    pub fn with_endpoint_reset(&self, end: End) -> Self {
        let Self::Connector { from, to, stroke } = self else {
            return self.clone();
        };

        let reset_endpoint = |ep: &Endpoint| match ep.at {
            EndpointAt::Reference(reference) => Endpoint {
                at: EndpointAt::Reference(Reference {
                    offset: Delta::ZERO,
                    out: 0,
                    ..reference
                }),
                terminal: ep.terminal.clone(),
            },
            EndpointAt::Absolute { .. } => ep.clone(),
        };

        match end {
            End::From => Self::Connector {
                from: reset_endpoint(from),
                to: to.clone(),
                stroke: stroke.clone(),
            },
            End::To => Self::Connector {
                from: from.clone(),
                to: reset_endpoint(to),
                stroke: stroke.clone(),
            },
        }
    }

    /// This figure with the terminal style of the targeted endpoint replaced.
    ///
    /// Non-connector figures come back unchanged. For connectors, only the targeted endpoint's
    /// `terminal` is updated to `terminal`, preserving its `at` position or reference (including
    /// `offset` and `out`) and leaving the other endpoint untouched.
    #[must_use]
    pub fn with_endpoint_terminal(&self, end: End, terminal: Terminal) -> Self {
        let Self::Connector { from, to, stroke } = self else {
            return self.clone();
        };

        match end {
            End::From => Self::Connector {
                from: Endpoint {
                    at: from.at,
                    terminal,
                },
                to: to.clone(),
                stroke: stroke.clone(),
            },
            End::To => Self::Connector {
                from: from.clone(),
                to: Endpoint {
                    at: to.at,
                    terminal,
                },
                stroke: stroke.clone(),
            },
        }
    }

    /// This figure with the targeted attached endpoint detached into an absolute canvas position.
    ///
    /// Non-connector figures, connectors with an already-detached targeted endpoint, and connectors
    /// whose targeted reference does not resolve in `diagram` come back unchanged. When the targeted
    /// endpoint is an attached [`EndpointAt::Reference`], it is converted into
    /// [`EndpointAt::Absolute`] at its current resolved canvas position and anchor departure
    /// direction (`reference.anchor.leaving()`), preserving its terminal style and leaving the other
    /// endpoint untouched.
    #[must_use]
    pub fn with_endpoint_detached(&self, end: End, diagram: &Diagram) -> Self {
        let Self::Connector { from, to, stroke } = self else {
            return self.clone();
        };

        let detach_endpoint = |ep: &Endpoint| match ep.at {
            EndpointAt::Reference(reference) => {
                if let Some(at) = ep.resolve(diagram) {
                    Endpoint {
                        at: EndpointAt::Absolute {
                            at,
                            leaving: reference.anchor.leaving(),
                        },
                        terminal: ep.terminal.clone(),
                    }
                } else {
                    ep.clone()
                }
            }
            EndpointAt::Absolute { .. } => ep.clone(),
        };

        match end {
            End::From => Self::Connector {
                from: detach_endpoint(from),
                to: to.clone(),
                stroke: stroke.clone(),
            },
            End::To => Self::Connector {
                from: from.clone(),
                to: detach_endpoint(to),
                stroke: stroke.clone(),
            },
        }
    }

    /// This figure with the targeted endpoint attached to `reference`.
    ///
    /// Non-connector figures and connectors whose `reference` names no figure or a figure that
    /// answers no anchor come back unchanged. Whichever kind the targeted endpoint was — detached
    /// ([`EndpointAt::Absolute`]) or already attached ([`EndpointAt::Reference`]) — it becomes
    /// [`EndpointAt::Reference`] at `reference`, replacing any previous target, anchor, offset and
    /// `out` with the ones `reference` carries, preserving its terminal style and leaving the other
    /// endpoint untouched. The leaving direction is `reference.anchor.leaving()` by construction.
    /// Attaching to the reference the endpoint already holds produces an equal shape.
    #[must_use]
    pub fn with_endpoint_attached(
        &self,
        end: End,
        reference: Reference,
        diagram: &Diagram,
    ) -> Self {
        let Self::Connector { from, to, stroke } = self else {
            return self.clone();
        };

        if diagram
            .get(reference.id)
            .and_then(|shape| shape.anchor(reference.anchor))
            .is_none()
        {
            return self.clone();
        }

        let attach_endpoint = |ep: &Endpoint| Endpoint {
            at: EndpointAt::Reference(reference),
            terminal: ep.terminal.clone(),
        };

        match end {
            End::From => Self::Connector {
                from: attach_endpoint(from),
                to: to.clone(),
                stroke: stroke.clone(),
            },
            End::To => Self::Connector {
                from: from.clone(),
                to: attach_endpoint(to),
                stroke: stroke.clone(),
            },
        }
    }

    /// This figure with the targeted endpoint set to an absolute point.
    ///
    /// Non-connector figures come back unchanged. The targeted endpoint becomes
    /// [`EndpointAt::Absolute`] at `at`, preserving its terminal style and leaving the other
    /// endpoint untouched. Its leaving direction is `leaving` when given, and otherwise the one it
    /// already leaves in ([`Endpoint::leaving`]) — which for an attached endpoint is derived from
    /// its anchor rather than resolved against `diagram`, so even a reference to a figure the
    /// diagram does not hold is rescued. An attached endpoint becomes an absolute one even when
    /// `at` coincides with the cell it resolved to, so the shape differs from the one it was.
    #[must_use]
    pub fn with_endpoint_point(&self, end: End, at: Pos, leaving: Option<Direction>) -> Self {
        let Self::Connector { from, to, stroke } = self else {
            return self.clone();
        };

        let point_endpoint = |ep: &Endpoint| Endpoint {
            at: EndpointAt::Absolute {
                at,
                leaving: leaving.unwrap_or_else(|| ep.leaving()),
            },
            terminal: ep.terminal.clone(),
        };

        match end {
            End::From => Self::Connector {
                from: point_endpoint(from),
                to: to.clone(),
                stroke: stroke.clone(),
            },
            End::To => Self::Connector {
                from: from.clone(),
                to: point_endpoint(to),
                stroke: stroke.clone(),
            },
        }
    }

    /// This figure with the departure direction of the targeted detached endpoint replaced.
    ///
    /// Non-connector figures, connectors with an attached targeted endpoint ([`EndpointAt::Reference`]),
    /// and connectors where the targeted endpoint already holds `leaving` come back unchanged.
    /// When the targeted endpoint is detached ([`EndpointAt::Absolute`]), its `leaving` direction is
    /// set to `leaving`, preserving its position and terminal style and leaving the other endpoint
    /// untouched.
    #[must_use]
    pub fn with_endpoint_leaving(&self, end: End, leaving: Direction) -> Self {
        let Self::Connector { from, to, stroke } = self else {
            return self.clone();
        };

        let update_endpoint = |ep: &Endpoint| match ep.at {
            EndpointAt::Absolute { at, .. } => Endpoint {
                at: EndpointAt::Absolute { at, leaving },
                terminal: ep.terminal.clone(),
            },
            EndpointAt::Reference(_) => ep.clone(),
        };

        match end {
            End::From => Self::Connector {
                from: update_endpoint(from),
                to: to.clone(),
                stroke: stroke.clone(),
            },
            End::To => Self::Connector {
                from: from.clone(),
                to: update_endpoint(to),
                stroke: stroke.clone(),
            },
        }
    }

    /// This figure with every reference **naming `id`** replaced by the point it was resolving to,
    /// or `None` when this figure holds no such reference and nothing changed.
    ///
    /// **All three kinds are matched, and the two that cannot hold a reference today are matched on
    /// purpose.** A `Box` and a `Line` hold their own `at` as a `Pos` rather than a `Position`, so
    /// the model's restriction — only a connector's endpoint may name another figure — is the type
    /// system's rather than a rule someone remembers. Each of those two arms becomes a
    /// `Position::Reference` arm the day [#89](https://github.com/andresmoschini/monospace/issues/89)
    /// widens it, and **nothing above this match changes**. Leaving them out would mean that
    /// widening rewrote the method rather than two lines of it.
    ///
    /// **It answers `Option<Self>` rather than `Self`,** for three reasons that are not all about
    /// tidiness. `None` is the ordinary answer and the crate already has that idiom — `Shape::anchor`
    /// answers `None` for a connector and `Endpoint::resolve` for a reference that does not resolve,
    /// and neither is a failure. It is the shape that pays forward: the alternative pays a clone for
    /// every figure on every removal, including the two that cannot change. And it **cannot report
    /// a rewrite that changed nothing**, which a figure coming back equal to what went in cannot
    /// distinguish from one that genuinely rewrote to the same value.
    ///
    /// **Both endpoints are rebuilt together, and that is what removes the need for anything that
    /// remembers which end is which.** A connector may hang from the same figure at **both** ends,
    /// at different anchors with different offsets, so the two frozen points differ: measured on a
    /// four-by-three box at the origin, `from` on its right side at offset `(0, 0)` and `to` on its
    /// bottom at offset `(1, 0)` freeze to `{3, 1}` and `{2, 2}`. An implementation that asked once
    /// and wrote twice would put the first point into both ends. **Both answers are computed before
    /// either endpoint is built**, the `(None, None)` arm is what says "this figure is not mine to
    /// rewrite", and the two `unwrap_or` calls are what keep the endpoint that was not frozen
    /// exactly as it was.
    #[must_use]
    pub(crate) fn with_frozen_references(&self, id: ShapeId, diagram: &Diagram) -> Option<Self> {
        match self {
            Self::Box { .. } | Self::Line { .. } => None,
            Self::Connector { from, to, stroke } => match (
                from.frozen_position(id, diagram),
                to.frozen_position(id, diagram),
            ) {
                (None, None) => None,
                (new_from, new_to) => Some(Self::Connector {
                    from: Endpoint {
                        at: new_from.unwrap_or(from.at),
                        ..from.clone()
                    },
                    to: Endpoint {
                        at: new_to.unwrap_or(to.at),
                        ..to.clone()
                    },
                    stroke: stroke.clone(),
                }),
            },
        }
    }

    /// This figure with every reference endpoint renamed according to `renames`.
    ///
    /// Each entry renames one original identity to its new one. A reference is renamed at most
    /// once, using the first entry whose original matches, and the replacement is never looked up
    /// again. References naming an identity not in `renames`, absolute endpoints, anchors, offsets,
    /// `out` values, terminals and every other field are preserved. Boxes and lines come back
    /// unchanged.
    #[must_use]
    pub fn with_renamed_references(&self, renames: &[(ShapeId, ShapeId)]) -> Self {
        match self {
            Self::Box { .. } | Self::Line { .. } => self.clone(),
            Self::Connector { from, to, stroke } => Self::Connector {
                from: Endpoint {
                    at: rename_endpoint_at(from.at, renames),
                    terminal: from.terminal.clone(),
                },
                to: Endpoint {
                    at: rename_endpoint_at(to.at, renames),
                    terminal: to.terminal.clone(),
                },
                stroke: stroke.clone(),
            },
        }
    }
}

fn rename_endpoint_at(at: EndpointAt, renames: &[(ShapeId, ShapeId)]) -> EndpointAt {
    match at {
        EndpointAt::Absolute { .. } => at,
        EndpointAt::Reference(mut reference) => {
            if let Some((_, new)) = renames.iter().find(|(old, _)| *old == reference.id) {
                reference.id = *new;
            }
            EndpointAt::Reference(reference)
        }
    }
}

/// Clamps `current + delta` to `min(current, floor)..=u16::MAX`.
///
/// A box dimension does not shrink below 2 (where `BoxShape` draws nothing, D2 of #284) and a line
/// length does not shrink below 1 (where `Line` draws nothing, D2 of #301). Growth stops at
/// `u16::MAX`. A dimension already below the floor is not touched by shrinking, and growing it by
/// one is allowed.
fn clamp_dimension(current: u16, delta: i16, floor: u16) -> u16 {
    let min = i64::from(current.min(floor));
    let max = i64::from(u16::MAX);
    let target = i64::from(current) + i64::from(delta);
    u16::try_from(target.clamp(min, max)).expect("clamped to u16 range")
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;

    use super::{Delta, End, Endpoint, EndpointAt, ResolvedAnchor, ResolvedEndpoint, Shape};
    use crate::{Anchor, Diagram, Reference, ShapeId};
    use monospace_core::{
        Buffer, CellReader, Direction, FigureLayer, Glyph, GlyphCatalog, Orientation, Pos, Size,
        StampMode, Stroke, Terminal, Text, Window, render,
    };

    /// The window the arrangement below is drawn in: two 3×3 boxes on an 11×3 canvas, which is the
    /// one the spec measures.
    const ORIGIN: Pos = Pos { x: 0, y: 0 };
    const WINDOW: Size = Size {
        width: 11,
        height: 3,
    };

    fn light() -> Stroke {
        Stroke::from("light")
    }

    fn box_at(x: i16) -> Shape {
        Shape::Box {
            at: Pos { x, y: 0 },
            size: Size {
                width: 3,
                height: 3,
            },
            stroke: light(),
            fill: None,
            text: None,
        }
    }

    /// The connector between the two boxes, each endpoint standing on the nearer box's border cell at
    /// the given position.
    fn connector(from: Terminal, to: Terminal) -> Shape {
        Shape::Connector {
            from: Endpoint::absolute(Pos { x: 2, y: 1 }, Direction::Right, from),
            to: Endpoint::absolute(Pos { x: 8, y: 1 }, Direction::Left, to),
            stroke: light(),
        }
    }

    /// A line across the same window, so all three kinds are one call away.
    fn line_at(x: i16) -> Shape {
        Shape::Line {
            at: Pos { x, y: 0 },
            len: 3,
            orientation: Orientation::Horizontal,
            stroke: light(),
        }
    }

    /// The connector of _an endpoint hangs from a side_ with its `from` named as a **reference** to
    /// `box_id`'s right side rather than as the point that side resolves to.
    fn hanging_from(box_id: ShapeId) -> Shape {
        Shape::Connector {
            from: Endpoint::reference(
                Reference::new(box_id, Anchor::Right, Delta { dx: 0, dy: 0 }, 0),
                Terminal::Arm,
            ),
            to: Endpoint::absolute(Pos { x: 7, y: 1 }, Direction::Left, Terminal::Arm),
            stroke: light(),
        }
    }

    /// `Shape::with_frozen_references` answers **`None` for every figure holding no reference to
    /// the figure it is asked about** — over **all three kinds** — and `Some` for the one that
    /// does.
    ///
    /// **Every one of the four is `None` and not a copy**, which is the whole claim. The alternative
    /// signature returned the figure itself and let the caller assign unconditionally, and a figure
    /// that comes back equal to what went in is indistinguishable from one that genuinely rewrote to
    /// the same value — so a test pinning the rewrite could not tell a working method from a clone
    /// that paid for every figure on every removal.
    ///
    /// **The `Box` and `Line` arms are what this test exists for.** Neither can hold a reference
    /// today — their own `at` is a `Pos` — so the model's restriction is the type system's rather
    /// than a rule someone remembers, and a `Box` answering `Some` is a clone being made for
    /// nothing. Both are pinned here so that
    /// [#89](https://github.com/andresmoschini/monospace/issues/89) widening them to a `Position`
    /// is **two lines** rather than the method: the arms are already there to become
    /// `Position::Reference` arms.
    ///
    /// **Asked of the method rather than through a `Diagram`.** A removal test would pass on a body
    /// that never asked this method at all, and the figures are built as `Shape` values with a
    /// diagram beside them for `resolve` to ask — the same way this module's existing tests build
    /// theirs.
    #[test]
    fn a_figure_holding_no_reference_answers_nothing_and_one_holding_one_freezes() {
        let beside = Diagram::new();
        let (beside, named) = beside.add(box_at(0));
        let (beside, another) = beside.add(box_at(8));

        // The two kinds that cannot hold a reference today, the connector holding none, and the
        // connector naming a figure that is not the one it is asked about.
        for holds_nothing in [
            box_at(0),
            line_at(0),
            connector(Terminal::Arm, Terminal::Arm),
            hanging_from(another),
        ] {
            assert_eq!(
                holds_nothing.with_frozen_references(named, &beside),
                None,
                "{holds_nothing:?} held nothing to freeze, so this is not that case"
            );
        }

        let holds_a_reference = hanging_from(named);
        let freezes = holds_a_reference
            .with_frozen_references(named, &beside)
            .expect("a connector naming the figure it is asked about freezes");
        let Shape::Connector { from, .. } = &freezes else {
            unreachable!("the figure above is a connector")
        };
        assert_eq!(
            from.at,
            EndpointAt::Absolute {
                at: Pos { x: 2, y: 1 },
                leaving: Direction::Right,
            },
            "the end did not freeze at the point its reference was resolving to"
        );
        assert_ne!(
            freezes, holds_a_reference,
            "the frozen figure is the one that went in, so nothing changed"
        );
    }

    /// A figure displaced by nothing at all comes back equal to itself.
    ///
    /// All three kinds rather than one, and a `Connector` among them because it moves through an
    /// `Endpoint`: a derive that stopped short of that struct would leave this case failing and
    /// every other one green. The widened derives are what make the rule sayable, and
    /// `displaced_by` taking `&self` is what makes it hold, since it builds a new value out of
    /// copies and cannot have touched the one it read.
    #[test]
    fn a_figure_displaced_by_nothing_comes_back_equal_to_itself() {
        let nothing = Delta { dx: 0, dy: 0 };

        for shape in [
            box_at(0),
            line_at(0),
            connector(Terminal::Arm, Terminal::Arm),
        ] {
            assert_eq!(shape.displaced_by(nothing), shape);
        }
    }

    /// A connector displaced through **one attached and one fixed endpoint** moves only the fixed
    /// one, and the attached one comes back byte for byte.
    ///
    /// The attached endpoint is built with a **non-zero offset, a non-zero `out` and a symbol
    /// terminal** so that each of the three is a value a wrong rule would have to preserve on
    /// purpose: growing the offset, resetting the standoff or falling back to an arm terminal all
    /// change something here. Compared by value rather than by picture, because the endpoint that
    /// must not move is the half a picture cannot show.
    #[test]
    fn displacing_a_connector_moves_only_its_absolute_endpoints() {
        let beside = Diagram::new();
        let (_beside, box_id) = beside.add(box_at(0));
        let attached = Endpoint::reference(
            Reference::new(box_id, Anchor::Right, Delta { dx: 1, dy: 2 }, 3),
            Terminal::Glyph {
                glyph: Glyph::new("▶").expect("one glyph"),
            },
        );
        let fixed = Endpoint::absolute(Pos { x: 9, y: 1 }, Direction::Left, Terminal::Arm);
        let connector = Shape::Connector {
            from: attached.clone(),
            to: fixed.clone(),
            stroke: light(),
        };

        let Shape::Connector { from, to, .. } = connector.displaced_by(Delta { dx: 2, dy: -1 })
        else {
            unreachable!("the figure above is a connector")
        };

        assert_eq!(
            from, attached,
            "the attached endpoint moved, or lost a part of what it carried"
        );
        assert_eq!(
            to,
            Endpoint::absolute(Pos { x: 11, y: 0 }, Direction::Left, Terminal::Arm),
            "the fixed endpoint did not take the delta, or its leaving direction changed"
        );
        assert_ne!(to, fixed, "the fixed endpoint did not move");
    }

    /// A connector whose **two endpoints are attached** comes back equal: there is nothing fixed for
    /// a displacement to move, and neither gap grows.
    ///
    /// The two references carry different figures, anchors, offsets and standoffs, so "equal" is a
    /// claim about the whole of both endpoints rather than about two values that happen to match.
    #[test]
    fn displacing_a_connector_with_two_references_comes_back_equal() {
        let beside = Diagram::new();
        let (beside, one) = beside.add(box_at(0));
        let (_beside, two) = beside.add(box_at(8));
        let connector = Shape::Connector {
            from: Endpoint::reference(
                Reference::new(one, Anchor::Right, Delta { dx: 1, dy: 2 }, 1),
                Terminal::Arm,
            ),
            to: Endpoint::reference(
                Reference::new(two, Anchor::Left, Delta { dx: 3, dy: 4 }, 5),
                Terminal::Glyph {
                    glyph: Glyph::new("◄").expect("one glyph"),
                },
            ),
            stroke: light(),
        };

        assert_eq!(connector.displaced_by(Delta { dx: 2, dy: -1 }), connector);
    }

    /// A connector whose **two endpoints are fixed** translates as a whole: both points take the
    /// delta, and neither leaving direction nor terminal changes.
    #[test]
    fn displacing_a_connector_with_two_absolute_endpoints_moves_both() {
        let connector = connector(Terminal::Arm, Terminal::Arm);
        let by = Delta { dx: -1, dy: 2 };

        let Shape::Connector { from, to, .. } = connector.displaced_by(by) else {
            unreachable!("the figure above is a connector")
        };
        let Shape::Connector {
            from: was_from,
            to: was_to,
            ..
        } = &connector
        else {
            unreachable!("the figure above is a connector")
        };

        assert_eq!(
            from,
            Endpoint::absolute(Pos { x: 1, y: 3 }, Direction::Right, Terminal::Arm)
        );
        assert_ne!(from, *was_from, "the starting endpoint did not move");
        assert_eq!(
            to,
            Endpoint::absolute(Pos { x: 7, y: 3 }, Direction::Left, Terminal::Arm)
        );
        assert_ne!(to, *was_to, "the ending endpoint did not move");
    }

    fn draw(shapes: Vec<Shape>) -> Buffer {
        let mut diagram = Diagram::new();
        for shape in shapes {
            diagram = diagram.add(shape).0;
        }
        let mut buffer = Buffer::new(Window {
            origin: ORIGIN,
            size: WINDOW,
        });
        diagram.draw(&mut buffer);
        buffer
    }

    /// The same three shapes added in the two orders the model distinguishes, which now that no
    /// shape carries a `mode` is the order of the `shapes` array and nothing else: the second box
    /// after the connector, and the second box before it. The two returned buffers differ only in what
    /// the connector's terminal did to the cell it shares with the left box's right-hand border.
    fn both_orders(from: Terminal, to: Terminal) -> (Buffer, Buffer) {
        (
            draw(vec![
                box_at(0),
                connector(from.clone(), to.clone()),
                box_at(8),
            ]),
            draw(vec![box_at(0), box_at(8), connector(from, to)]),
        )
    }

    fn text_of(buffer: &Buffer) -> String {
        render(buffer, &GlyphCatalog::light(), buffer.window())
    }

    fn glyph_terminals() -> (Terminal, Terminal) {
        (
            Terminal::Glyph {
                glyph: Glyph::new("◄").expect("one glyph"),
            },
            Terminal::Glyph {
                glyph: Glyph::new("►").expect("one glyph"),
            },
        )
    }

    /// A glyph terminal is decided on every side, so nothing composes into the cell it shares
    /// with the left box's border and whichever figure is in front keeps it. Two orders, two
    /// pictures, and the one drawn between the boxes has lost that border cell.
    #[test]
    fn glyph_terminals_draw_two_different_pictures_and_the_border_cell_is_lost_in_one() {
        let (from, to) = glyph_terminals();
        let (second_box_after, second_box_before) = both_orders(from, to);

        assert_ne!(text_of(&second_box_after), text_of(&second_box_before));
        assert_eq!(
            text_of(&second_box_after),
            concat!("┌─┐     ┌─┐\n", "│ ◄─────│ │\n", "└─┘     └─┘\n")
        );
        assert_eq!(
            text_of(&second_box_before),
            concat!("┌─┐     ┌─┐\n", "│ ◄─────► │\n", "└─┘     └─┘\n")
        );

        // (2, 1) is the left box's own border cell, where its two terminals stand. With the connector
        // in front the cell holds a decided literal and the border is gone; with the box in front
        // the connector's two literals are what got overwritten, and what survives is the border's own
        // undecided cell. Either way the cell is decided, which is what distinguishes this from an
        // arm terminal and what the other test below measures.
        let at = Pos { x: 2, y: 1 };
        for buffer in [&second_box_after, &second_box_before] {
            let cell = buffer.cell(at).expect("the connector writes this cell");
            assert!(cell.is_decided(), "{cell:?} at (2, 1) should be decided");
        }
    }

    /// An arm terminal leaves three sides undecided, so whatever reaches the cell afterwards still
    /// joins it. Both orders therefore draw the same picture, and the border cell is a junction in
    /// each — the equality the two rendered files measured, made permanent.
    #[test]
    fn arm_terminals_draw_one_identical_picture_with_a_junction_in_both_orders() {
        let (second_box_after, second_box_before) = both_orders(Terminal::Arm, Terminal::Arm);

        assert_eq!(text_of(&second_box_after), text_of(&second_box_before));
        assert_eq!(
            text_of(&second_box_after),
            concat!("┌─┐     ┌─┐\n", "│ ├─────┤ │\n", "└─┘     └─┘\n")
        );

        // The border cell each connector terminal stands on: a junction in both orders, and a cell
        // that is not decided in either, which is what leaves the other three sides open for the
        // box to join.
        for buffer in [&second_box_after, &second_box_before] {
            let cell = buffer
                .cell(Pos { x: 2, y: 1 })
                .expect("the connector writes this cell");
            assert!(!cell.is_decided(), "{cell:?} at (2, 1) should be undecided");
        }
    }

    /// A box holding a text, drawn into a window wide and tall enough for it.
    fn box_with_text(size: Size, content: &str) -> Shape {
        Shape::Box {
            at: ORIGIN,
            size,
            stroke: light(),
            fill: None,
            text: Some(
                Text::new(content)
                    .unwrap_or_else(|| panic!("{content:?} has no control character")),
            ),
        }
    }

    fn drawn_in(size: Size, shape: &Shape) -> String {
        let mut buffer = Buffer::new(Window {
            origin: ORIGIN,
            size,
        });
        shape.draw(
            &mut FigureLayer::new(&mut buffer, StampMode::Above),
            &Diagram::new(),
        );
        text_of(&buffer)
    }

    /// Rule 6 - an 8x5 box centres `hi` in its 6x3 interior, which puts it at `(3, 2)`.
    #[test]
    fn a_box_centres_its_text_in_the_interior() {
        let size = Size {
            width: 8,
            height: 5,
        };

        assert_eq!(
            drawn_in(size, &box_with_text(size, "hi")),
            "┌──────┐\n│      │\n│  hi  │\n│      │\n└──────┘\n"
        );
    }

    /// Rule 6 - a 2x2 box has a 0x0 interior, and its text still draws: `x` lands on the
    /// bottom-right corner rather than being skipped.
    #[test]
    fn a_two_by_two_box_draws_its_text_on_the_corner() {
        let size = Size {
            width: 2,
            height: 2,
        };

        assert_eq!(drawn_in(size, &box_with_text(size, "x")), "┌┐\n└x\n");
    }

    /// Rule 6 - two lines in an 8x5 box: the interior is 6x3, `dy` is zero and both lines start
    /// at `(2, 1)` and `(2, 2)`.
    #[test]
    fn a_box_centres_two_lines_in_the_interior() {
        let size = Size {
            width: 8,
            height: 5,
        };

        assert_eq!(
            drawn_in(size, &box_with_text(size, "one\ntwo")),
            "┌──────┐\n│ one  │\n│ two  │\n│      │\n└──────┘\n"
        );
    }

    /// Rule 6 - a label wider than the interior is not clipped to it: in a 5x3 box the 3x1
    /// interior puts `hello` at `x` 0, so it covers the border on both sides.
    #[test]
    fn a_box_draws_text_wider_than_its_interior() {
        let size = Size {
            width: 5,
            height: 3,
        };

        assert_eq!(
            drawn_in(size, &box_with_text(size, "hello")),
            "┌───┐\nhello\n└───┘\n"
        );
    }

    /// Rule 7 - a box without text draws exactly what it drew before the field existed.
    #[test]
    fn a_box_without_text_draws_what_it_drew_before() {
        let size = Size {
            width: 8,
            height: 5,
        };
        let without = Shape::Box {
            at: ORIGIN,
            size,
            stroke: light(),
            fill: None,
            text: None,
        };

        assert_eq!(
            drawn_in(size, &without),
            "┌──────┐\n│      │\n│      │\n│      │\n└──────┘\n"
        );
    }

    /// Rule 7 - the fill is drawn first and the text second, so the text wins where the two meet.
    #[test]
    fn a_filled_box_draws_its_text_over_the_fill() {
        let size = Size {
            width: 6,
            height: 3,
        };
        let filled = Shape::Box {
            at: ORIGIN,
            size,
            stroke: light(),
            fill: Some(Glyph::new("░").expect("\"░\" is one glyph")),
            text: Text::new("hi"),
        };

        assert_eq!(drawn_in(size, &filled), "┌────┐\n│░hi░│\n└────┘\n");
    }

    /// Rule 8 - displacing a box moves its text with it, because the text has no position of its
    /// own: the same figure at `(2, 1)` draws the same `hi` two columns right and one row down.
    #[test]
    fn displacing_a_box_moves_its_text() {
        let size = Size {
            width: 8,
            height: 5,
        };
        let displaced = box_with_text(size, "hi").displaced_by(Delta { dx: 2, dy: 1 });

        assert_eq!(
            drawn_in(
                Size {
                    width: 10,
                    height: 6,
                },
                &displaced,
            ),
            concat!(
                "          \n",
                "  ┌──────┐\n",
                "  │      │\n",
                "  │  hi  │\n",
                "  │      │\n",
                "  └──────┘\n",
            )
        );
    }

    /// Rule 8 - text is not an identity: a box answers the same four anchors with a text as
    /// without one, and the text is never an anchor or a reference target of its own.
    #[test]
    fn a_box_with_text_answers_the_same_anchors() {
        let size = Size {
            width: 8,
            height: 5,
        };
        let without = box_with_text(size, "");
        let with = box_with_text(size, "hi");

        for anchor in [Anchor::Top, Anchor::Right, Anchor::Bottom, Anchor::Left] {
            assert_eq!(with.anchor(anchor), without.anchor(anchor), "{anchor:?}");
        }
    }

    /// An attached endpoint derives its leaving direction from its anchor's outward normal, draws
    /// its route and symbol in that direction, and preserves that leaving direction when frozen by
    /// removing the referenced shape.
    #[test]
    fn an_attached_endpoint_derives_its_leaving_direction_and_preserves_it_on_freeze() {
        use monospace_core::SymbolStyleName;

        let style = SymbolStyleName::from("solid");
        let nothing = Delta { dx: 0, dy: 0 };
        let the_box = Shape::Box {
            at: Pos { x: 5, y: 5 },
            size: Size {
                width: 5,
                height: 5,
            },
            stroke: light(),
            fill: None,
            text: None,
        };

        for (anchor, expected_leaving, far_point, far_leaving) in [
            (
                Anchor::Top,
                Direction::Up,
                Pos { x: 7, y: 1 },
                Direction::Down,
            ),
            (
                Anchor::Right,
                Direction::Right,
                Pos { x: 13, y: 7 },
                Direction::Left,
            ),
            (
                Anchor::Bottom,
                Direction::Down,
                Pos { x: 7, y: 13 },
                Direction::Up,
            ),
            (
                Anchor::Left,
                Direction::Left,
                Pos { x: 1, y: 7 },
                Direction::Right,
            ),
        ] {
            let diagram = Diagram::new();
            let (d, box_id) = diagram.add(the_box.clone());
            let from_endpoint = Endpoint::reference(
                Reference::new(box_id, anchor, nothing, 0),
                Terminal::Symbol {
                    style: style.clone(),
                },
            );
            assert_eq!(from_endpoint.leaving(), expected_leaving);
            assert_eq!(from_endpoint.at.leaving(), expected_leaving);

            let (d, connector_id) = d.add(Shape::Connector {
                from: from_endpoint,
                to: Endpoint::absolute(far_point, far_leaving, Terminal::Arm),
                stroke: light(),
            });

            // The diagram draws the connector leaving in the anchor's outward direction.
            let mut buffer = Buffer::new(Window {
                origin: Pos { x: 0, y: 0 },
                size: Size {
                    width: 15,
                    height: 15,
                },
            });
            d.draw(&mut buffer);

            // Removing the box freezes the endpoint to an absolute position with the anchor's leaving direction.
            let d_after = d.remove(box_id);
            let Shape::Connector {
                from: frozen_from, ..
            } = d_after
                .get(connector_id)
                .expect("connector still in diagram")
            else {
                unreachable!()
            };

            let border_at = the_box.anchor(anchor).expect("box answers all anchors");
            let expected_at = anchor.outward(1).apply(border_at);
            assert_eq!(
                frozen_from.at,
                EndpointAt::Absolute {
                    at: expected_at,
                    leaving: expected_leaving,
                }
            );
            assert_eq!(frozen_from.leaving(), expected_leaving);
        }
    }

    #[test]
    fn a_resized_box_keeps_its_position_stroke_fill_and_text() {
        let size = Size {
            width: 8,
            height: 5,
        };
        let original = box_with_text(size, "hi");
        let resized = original.resized_by(Delta { dx: 2, dy: 1 });

        let Shape::Box {
            at,
            size: new_size,
            stroke,
            fill,
            text,
        } = resized
        else {
            panic!("expected box");
        };

        assert_eq!(at, Pos { x: 0, y: 0 });
        assert_eq!(
            new_size,
            Size {
                width: 10,
                height: 6
            }
        );
        assert_eq!(stroke, Stroke::from("light"));
        assert_eq!(fill, None);
        assert_eq!(text, Some(Text::new("hi").unwrap()));
    }

    #[test]
    fn a_box_does_not_shrink_below_two() {
        let the_box = Shape::Box {
            at: Pos { x: 0, y: 0 },
            size: Size {
                width: 2,
                height: 2,
            },
            stroke: light(),
            fill: None,
            text: None,
        };

        let shrunk = the_box.resized_by(Delta { dx: -1, dy: -1 });
        let Shape::Box { size, .. } = shrunk else {
            panic!("expected box");
        };
        assert_eq!(
            size,
            Size {
                width: 2,
                height: 2
            }
        );
    }

    #[test]
    fn a_box_below_two_is_not_shrunk_further() {
        let the_box = Shape::Box {
            at: Pos { x: 0, y: 0 },
            size: Size {
                width: 1,
                height: 5,
            },
            stroke: light(),
            fill: None,
            text: None,
        };

        let shrunk = the_box.resized_by(Delta { dx: -1, dy: 0 });
        let Shape::Box { size, .. } = shrunk else {
            panic!("expected box");
        };
        assert_eq!(size.width, 1);

        let grown = the_box.resized_by(Delta { dx: 1, dy: 0 });
        let Shape::Box {
            size: grown_size, ..
        } = grown
        else {
            panic!("expected box");
        };
        assert_eq!(grown_size.width, 2);
    }

    #[test]
    fn growth_stops_at_the_largest_size() {
        let the_box = Shape::Box {
            at: Pos { x: 0, y: 0 },
            size: Size {
                width: u16::MAX,
                height: u16::MAX,
            },
            stroke: light(),
            fill: None,
            text: None,
        };

        let grown = the_box.resized_by(Delta { dx: 1, dy: 1 });
        let Shape::Box { size, .. } = grown else {
            panic!("expected box");
        };
        assert_eq!(
            size,
            Size {
                width: u16::MAX,
                height: u16::MAX
            }
        );
    }

    #[test]
    fn a_horizontal_line_is_resized_along_its_row() {
        let line = Shape::Line {
            at: Pos { x: 2, y: 3 },
            len: 4,
            orientation: Orientation::Horizontal,
            stroke: light(),
        };
        assert_eq!(
            line.resized_by(Delta { dx: 1, dy: 0 }),
            Shape::Line {
                at: Pos { x: 2, y: 3 },
                len: 5,
                orientation: Orientation::Horizontal,
                stroke: light(),
            }
        );
        assert_eq!(
            line.resized_by(Delta { dx: -1, dy: 0 }),
            Shape::Line {
                at: Pos { x: 2, y: 3 },
                len: 3,
                orientation: Orientation::Horizontal,
                stroke: light(),
            }
        );
        assert_eq!(line.resized_by(Delta { dx: 0, dy: 1 }), line);
        assert_eq!(line.resized_by(Delta { dx: 0, dy: -1 }), line);
    }

    #[test]
    fn a_vertical_line_is_resized_along_its_column() {
        let line = Shape::Line {
            at: Pos { x: 2, y: 3 },
            len: 4,
            orientation: Orientation::Vertical,
            stroke: light(),
        };
        assert_eq!(
            line.resized_by(Delta { dx: 0, dy: 1 }),
            Shape::Line {
                at: Pos { x: 2, y: 3 },
                len: 5,
                orientation: Orientation::Vertical,
                stroke: light(),
            }
        );
        assert_eq!(
            line.resized_by(Delta { dx: 0, dy: -1 }),
            Shape::Line {
                at: Pos { x: 2, y: 3 },
                len: 3,
                orientation: Orientation::Vertical,
                stroke: light(),
            }
        );
        assert_eq!(line.resized_by(Delta { dx: 1, dy: 0 }), line);
        assert_eq!(line.resized_by(Delta { dx: -1, dy: 0 }), line);
    }

    #[test]
    fn a_line_keeps_its_position_orientation_and_stroke_when_resized() {
        let stroke = Stroke::from("heavy");
        let line = Shape::Line {
            at: Pos { x: 5, y: 7 },
            len: 4,
            orientation: Orientation::Horizontal,
            stroke: stroke.clone(),
        };
        let resized = line.resized_by(Delta { dx: 2, dy: 0 });
        let Shape::Line {
            at,
            len,
            orientation,
            stroke: actual_stroke,
        } = resized
        else {
            panic!("expected line");
        };
        assert_eq!(at, Pos { x: 5, y: 7 });
        assert_eq!(len, 6);
        assert_eq!(orientation, Orientation::Horizontal);
        assert_eq!(actual_stroke, stroke);
    }

    #[test]
    fn a_line_does_not_shrink_below_one() {
        let line = Shape::Line {
            at: Pos { x: 0, y: 0 },
            len: 5,
            orientation: Orientation::Horizontal,
            stroke: light(),
        };
        assert_eq!(
            line.resized_by(Delta { dx: -1, dy: 0 }),
            Shape::Line {
                at: Pos { x: 0, y: 0 },
                len: 4,
                orientation: Orientation::Horizontal,
                stroke: light(),
            }
        );
        let min_line = Shape::Line {
            at: Pos { x: 0, y: 0 },
            len: 1,
            orientation: Orientation::Horizontal,
            stroke: light(),
        };
        assert_eq!(min_line.resized_by(Delta { dx: -1, dy: 0 }), min_line);
        assert_eq!(min_line.resized_by(Delta { dx: -50, dy: 0 }), min_line);
    }

    #[test]
    fn a_zero_length_line_is_not_shrunk_and_grows_to_one() {
        let h_zero = Shape::Line {
            at: Pos { x: 0, y: 0 },
            len: 0,
            orientation: Orientation::Horizontal,
            stroke: light(),
        };
        assert_eq!(h_zero.resized_by(Delta { dx: -1, dy: 0 }), h_zero);
        assert_eq!(
            h_zero.resized_by(Delta { dx: 1, dy: 0 }),
            Shape::Line {
                at: Pos { x: 0, y: 0 },
                len: 1,
                orientation: Orientation::Horizontal,
                stroke: light(),
            }
        );

        let v_zero = Shape::Line {
            at: Pos { x: 0, y: 0 },
            len: 0,
            orientation: Orientation::Vertical,
            stroke: light(),
        };
        assert_eq!(v_zero.resized_by(Delta { dx: 0, dy: -1 }), v_zero);
        assert_eq!(
            v_zero.resized_by(Delta { dx: 0, dy: 1 }),
            Shape::Line {
                at: Pos { x: 0, y: 0 },
                len: 1,
                orientation: Orientation::Vertical,
                stroke: light(),
            }
        );
    }

    #[test]
    fn a_line_grows_no_further_than_u16_max() {
        let max_line = Shape::Line {
            at: Pos { x: 0, y: 0 },
            len: u16::MAX,
            orientation: Orientation::Horizontal,
            stroke: light(),
        };
        assert_eq!(max_line.resized_by(Delta { dx: 1, dy: 0 }), max_line);
    }

    #[test]
    fn a_connector_is_not_resized() {
        let conn = connector(Terminal::Arm, Terminal::Arm);
        assert_eq!(conn.resized_by(Delta { dx: 2, dy: 3 }), conn);
    }

    #[test]
    fn a_box_and_a_line_can_be_resized_and_a_connector_cannot() {
        assert!(box_at(0).can_resize());
        assert!(line_at(0).can_resize());
        assert!(!connector(Terminal::Arm, Terminal::Arm).can_resize());
    }

    #[test]
    fn a_connector_is_never_resized() {
        let delta = Delta { dx: 2, dy: 3 };
        let conn = connector(Terminal::Arm, Terminal::Arm);
        assert!(!conn.can_resize());
        assert_eq!(conn.resized_by(delta), conn);
    }

    #[test]
    fn a_box_can_be_resized() {
        let the_box = box_at(0);
        assert!(the_box.can_resize());
        assert_ne!(the_box.resized_by(Delta { dx: 2, dy: 3 }), the_box);
    }

    #[test]
    fn a_box_changes_only_its_stroke() {
        let the_box = Shape::Box {
            at: Pos { x: 2, y: 3 },
            size: Size {
                width: 5,
                height: 4,
            },
            stroke: light(),
            fill: Some(Glyph::new("x").unwrap()),
            text: Some(Text::new("hi").unwrap()),
        };
        let double = Stroke::from("double");
        let updated = the_box.with_stroke(double.clone());
        assert_eq!(
            updated,
            Shape::Box {
                at: Pos { x: 2, y: 3 },
                size: Size {
                    width: 5,
                    height: 4,
                },
                stroke: double,
                fill: Some(Glyph::new("x").unwrap()),
                text: Some(Text::new("hi").unwrap()),
            }
        );
    }

    #[test]
    fn a_line_changes_only_its_stroke() {
        let the_line = Shape::Line {
            at: Pos { x: 1, y: 2 },
            len: 4,
            orientation: Orientation::Vertical,
            stroke: light(),
        };
        let heavy = Stroke::from("heavy");
        let updated = the_line.with_stroke(heavy.clone());
        assert_eq!(
            updated,
            Shape::Line {
                at: Pos { x: 1, y: 2 },
                len: 4,
                orientation: Orientation::Vertical,
                stroke: heavy,
            }
        );
    }

    #[test]
    fn a_connector_changes_only_its_stroke() {
        let the_connector = connector(Terminal::Arm, Terminal::Arm);
        let ascii = Stroke::from("ascii");
        let updated = the_connector.with_stroke(ascii.clone());
        match (the_connector, updated) {
            (
                Shape::Connector {
                    from: f1,
                    to: t1,
                    stroke: s1,
                },
                Shape::Connector {
                    from: f2,
                    to: t2,
                    stroke: s2,
                },
            ) => {
                assert_eq!(f1, f2);
                assert_eq!(t1, t2);
                assert_eq!(s1, light());
                assert_eq!(s2, ascii);
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn with_rotated_orientation_toggles_a_line_and_keeps_position_length_and_stroke() {
        let horizontal = Shape::Line {
            at: Pos { x: 2, y: 3 },
            len: 5,
            orientation: Orientation::Horizontal,
            stroke: light(),
        };
        let rotated = horizontal.with_rotated_orientation();
        assert_eq!(
            rotated,
            Shape::Line {
                at: Pos { x: 2, y: 3 },
                len: 5,
                orientation: Orientation::Vertical,
                stroke: light(),
            }
        );
        assert_eq!(rotated.with_rotated_orientation(), horizontal);
    }

    #[test]
    fn with_rotated_orientation_on_a_box_or_connector_changes_nothing() {
        let the_box = Shape::Box {
            at: Pos { x: 2, y: 3 },
            size: Size {
                width: 5,
                height: 4,
            },
            stroke: light(),
            fill: None,
            text: None,
        };
        assert_eq!(the_box.with_rotated_orientation(), the_box);

        let the_connector = connector(Terminal::Arm, Terminal::Arm);
        assert_eq!(the_connector.with_rotated_orientation(), the_connector);
    }

    #[test]
    fn with_text_changes_only_a_box() {
        let the_box = Shape::Box {
            at: Pos { x: 2, y: 3 },
            size: Size {
                width: 5,
                height: 4,
            },
            stroke: light(),
            fill: Some(Glyph::new("x").unwrap()),
            text: None,
        };
        let text = Text::new("hi").unwrap();

        assert_eq!(
            the_box.with_text(Some(text.clone())),
            Shape::Box {
                at: Pos { x: 2, y: 3 },
                size: Size {
                    width: 5,
                    height: 4,
                },
                stroke: light(),
                fill: Some(Glyph::new("x").unwrap()),
                text: Some(text),
            }
        );
    }

    #[test]
    fn with_text_on_a_line_or_connector_changes_nothing() {
        let the_line = Shape::Line {
            at: Pos { x: 1, y: 2 },
            len: 4,
            orientation: Orientation::Vertical,
            stroke: light(),
        };
        let the_connector = connector(Terminal::Arm, Terminal::Arm);
        let text = Text::new("hi").unwrap();

        assert_eq!(the_line.with_text(Some(text.clone())), the_line);
        assert_eq!(the_connector.with_text(Some(text)), the_connector);
    }

    #[test]
    fn setting_the_same_text_is_no_change() {
        let text = Text::new("hi").unwrap();
        let the_box = Shape::Box {
            at: Pos { x: 2, y: 3 },
            size: Size {
                width: 5,
                height: 4,
            },
            stroke: light(),
            fill: None,
            text: Some(text.clone()),
        };

        assert_eq!(the_box.with_text(Some(text)), the_box);
    }

    #[test]
    fn with_inverted_terminals_swaps_from_and_to_terminals_on_a_connector() {
        use monospace_core::SymbolStyleName;

        let arm = Terminal::Arm;
        let solid = Terminal::Symbol {
            style: SymbolStyleName::from("solid"),
        };
        let connector = connector(arm.clone(), solid.clone());
        let inverted = connector.with_inverted_terminals();

        match (connector, inverted) {
            (
                Shape::Connector {
                    from: f1,
                    to: t1,
                    stroke: s1,
                },
                Shape::Connector {
                    from: f2,
                    to: t2,
                    stroke: s2,
                },
            ) => {
                assert_eq!(f1.terminal, arm);
                assert_eq!(t1.terminal, solid);
                assert_eq!(f2.terminal, solid);
                assert_eq!(t2.terminal, arm);
                assert_eq!(f1.at, f2.at);
                assert_eq!(t1.at, t2.at);
                assert_eq!(s1, s2);
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn with_inverted_terminals_on_a_box_or_line_changes_nothing() {
        let the_box = Shape::Box {
            at: Pos { x: 2, y: 3 },
            size: Size {
                width: 5,
                height: 4,
            },
            stroke: light(),
            fill: None,
            text: None,
        };
        let the_line = Shape::Line {
            at: Pos { x: 1, y: 2 },
            len: 4,
            orientation: Orientation::Vertical,
            stroke: light(),
        };

        assert_eq!(the_box.with_inverted_terminals(), the_box);
        assert_eq!(the_line.with_inverted_terminals(), the_line);
    }

    #[test]
    fn with_inverted_terminals_preserves_endpoint_geometry_and_attachments() {
        use monospace_core::SymbolStyleName;

        let (_, box_id) = Diagram::new().add(box_at(0));
        let from_at = EndpointAt::Reference(Reference::new(
            box_id,
            Anchor::Right,
            Delta { dx: 1, dy: 2 },
            3,
        ));
        let to_at = EndpointAt::Absolute {
            at: Pos { x: 15, y: 8 },
            leaving: Direction::Left,
        };

        let conn = Shape::Connector {
            from: Endpoint {
                at: from_at,
                terminal: Terminal::Arm,
            },
            to: Endpoint {
                at: to_at,
                terminal: Terminal::Symbol {
                    style: SymbolStyleName::from("solid"),
                },
            },
            stroke: light(),
        };

        let inverted = conn.with_inverted_terminals();
        match inverted {
            Shape::Connector { from, to, stroke } => {
                assert_eq!(from.at, from_at);
                assert_eq!(to.at, to_at);
                assert_eq!(
                    from.terminal,
                    Terminal::Symbol {
                        style: SymbolStyleName::from("solid")
                    }
                );
                assert_eq!(to.terminal, Terminal::Arm);
                assert_eq!(stroke, light());
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn effective_out_offsets_non_arm_terminals_by_one_and_is_additive() {
        use monospace_core::SymbolStyleName;

        let nothing = Delta { dx: 0, dy: 0 };
        let symbol = Terminal::Symbol {
            style: SymbolStyleName::from("solid"),
        };
        let glyph = Terminal::Glyph {
            glyph: Glyph::new("x").unwrap(),
        };
        let arm = Terminal::Arm;

        let (_, dummy_id) = Diagram::new().add(box_at(0));
        let at_ref =
            |out: i16| EndpointAt::Reference(Reference::new(dummy_id, Anchor::Right, nothing, out));

        // Arm terminal sits on the border (out + 0).
        assert_eq!(at_ref(0).effective_out(&arm), 0);
        assert_eq!(
            Endpoint::reference(
                Reference::new(dummy_id, Anchor::Right, nothing, 0),
                arm.clone(),
            )
            .effective_out(),
            0
        );

        // Non-arm terminals stand one cell outward by default (out + 1).
        assert_eq!(at_ref(0).effective_out(&symbol), 1);
        assert_eq!(at_ref(0).effective_out(&glyph), 1);

        // Explicit out is additive (out + 1).
        assert_eq!(at_ref(1).effective_out(&symbol), 2);
        assert_eq!(at_ref(2).effective_out(&symbol), 3);

        // Explicit negative out allows placing back on the border.
        assert_eq!(at_ref(-1).effective_out(&symbol), 0);

        // Absolute endpoint always yields 0 outward offset.
        let absolute = EndpointAt::Absolute {
            at: Pos { x: 3, y: 3 },
            leaving: Direction::Right,
        };
        assert_eq!(absolute.effective_out(&symbol), 0);
        assert_eq!(absolute.effective_out(&arm), 0);
    }

    #[test]
    fn endpoint_resolves_with_terminal_offsetting_non_arm_terminals_by_one() {
        use monospace_core::SymbolStyleName;

        let nothing = Delta { dx: 0, dy: 0 };
        let symbol = Terminal::Symbol {
            style: SymbolStyleName::from("solid"),
        };
        let glyph = Terminal::Glyph {
            glyph: Glyph::new("x").unwrap(),
        };
        let arm = Terminal::Arm;

        let the_box = Shape::Box {
            at: Pos { x: 5, y: 5 },
            size: Size {
                width: 5,
                height: 5,
            },
            stroke: light(),
            fill: None,
            text: None,
        };

        let diagram = Diagram::new();
        let (diagram, box_id) = diagram.add(the_box);

        // Test each of the four anchors: side_centre and outward(1)
        for (anchor, expected_normal) in [
            (Anchor::Top, Delta { dx: 0, dy: -1 }),
            (Anchor::Right, Delta { dx: 1, dy: 0 }),
            (Anchor::Bottom, Delta { dx: 0, dy: 1 }),
            (Anchor::Left, Delta { dx: -1, dy: 0 }),
        ] {
            let border_point = diagram.get(box_id).unwrap().anchor(anchor).unwrap();
            let outward_point = expected_normal.apply(border_point);

            // Arm sits on the border
            let arm_ep =
                Endpoint::reference(Reference::new(box_id, anchor, nothing, 0), arm.clone());
            assert_eq!(arm_ep.resolve(&diagram), Some(border_point));

            // Symbol stands 1 cell outward by default (D1)
            let symbol_ep =
                Endpoint::reference(Reference::new(box_id, anchor, nothing, 0), symbol.clone());
            assert_eq!(symbol_ep.resolve(&diagram), Some(outward_point));

            // Glyph stands 1 cell outward by default (D1)
            let glyph_ep =
                Endpoint::reference(Reference::new(box_id, anchor, nothing, 0), glyph.clone());
            assert_eq!(glyph_ep.resolve(&diagram), Some(outward_point));

            // Explicit out is additive (D2): out: 1 gives 2 cells outward
            let outward_2 = Delta {
                dx: expected_normal.dx * 2,
                dy: expected_normal.dy * 2,
            }
            .apply(border_point);
            let out_1_ep =
                Endpoint::reference(Reference::new(box_id, anchor, nothing, 1), symbol.clone());
            assert_eq!(out_1_ep.resolve(&diagram), Some(outward_2));

            // Explicit out: -1 places non-arm back on the border (D2)
            let out_neg1_ep =
                Endpoint::reference(Reference::new(box_id, anchor, nothing, -1), symbol.clone());
            assert_eq!(out_neg1_ep.resolve(&diagram), Some(border_point));

            // Symmetry between from and to (D3): constructing from or to behaves identically
            let connector_from =
                Endpoint::reference(Reference::new(box_id, anchor, nothing, 0), symbol.clone());
            let connector_to =
                Endpoint::reference(Reference::new(box_id, anchor, nothing, 0), symbol.clone());
            assert_eq!(
                connector_from.resolve(&diagram),
                connector_to.resolve(&diagram)
            );
        }

        // Resolving an endpoint referencing an absent shape yields None
        let absent_id = ShapeId::new(std::num::NonZeroU16::new(999).unwrap());
        let absent_ep =
            Endpoint::reference(Reference::new(absent_id, Anchor::Top, nothing, 0), symbol);
        assert_eq!(absent_ep.resolve(&diagram), None);
    }

    #[test]
    fn attached_connectors_draw_non_arm_terminals_one_cell_outward_preserving_borders() {
        use monospace_core::SymbolStyleName;

        let nothing = Delta { dx: 0, dy: 0 };
        let symbol = Terminal::Symbol {
            style: SymbolStyleName::from("solid"),
        };
        let catalog = GlyphCatalog::union([GlyphCatalog::light(), GlyphCatalog::solid()]);
        let window = Window {
            origin: ORIGIN,
            size: WINDOW,
        };

        // Example 1: Arm to Symbol. Left box at 0..3, right box at 8..11.
        let d = Diagram::new();
        let (d, left_id) = d.add(box_at(0));
        let (d, right_id) = d.add(box_at(8));
        let (d1, _) = d.add(Shape::Connector {
            from: Endpoint::reference(
                Reference::new(left_id, Anchor::Right, nothing, 0),
                Terminal::Arm,
            ),
            to: Endpoint::reference(
                Reference::new(right_id, Anchor::Left, nothing, 0),
                symbol.clone(),
            ),
            stroke: light(),
        });

        let mut buf1 = Buffer::new(window);
        d1.draw(&mut buf1);
        assert_eq!(
            render(&buf1, &catalog, window),
            concat!("┌─┐     ┌─┐\n", "│ ├────▶│ │\n", "└─┘     └─┘\n")
        );

        // Example 3: Bidirectional arrows between both boxes.
        let d = Diagram::new();
        let (d, left_id) = d.add(box_at(0));
        let (d, right_id) = d.add(box_at(8));
        let (d3, _) = d.add(Shape::Connector {
            from: Endpoint::reference(
                Reference::new(left_id, Anchor::Right, nothing, 0),
                symbol.clone(),
            ),
            to: Endpoint::reference(Reference::new(right_id, Anchor::Left, nothing, 0), symbol),
            stroke: light(),
        });

        let mut buf3 = Buffer::new(window);
        d3.draw(&mut buf3);
        assert_eq!(
            render(&buf3, &catalog, window),
            concat!("┌─┐     ┌─┐\n", "│ │◀───▶│ │\n", "└─┘     └─┘\n")
        );

        // Arm terminals continue composing into junctions on both sides.
        let d = Diagram::new();
        let (d, left_id) = d.add(box_at(0));
        let (d, right_id) = d.add(box_at(8));
        let (da, _) = d.add(Shape::Connector {
            from: Endpoint::reference(
                Reference::new(left_id, Anchor::Right, nothing, 0),
                Terminal::Arm,
            ),
            to: Endpoint::reference(
                Reference::new(right_id, Anchor::Left, nothing, 0),
                Terminal::Arm,
            ),
            stroke: light(),
        });

        let mut buf_junctions = Buffer::new(window);
        da.draw(&mut buf_junctions);
        assert_eq!(
            render(&buf_junctions, &catalog, window),
            concat!("┌─┐     ┌─┐\n", "│ ├─────┤ │\n", "└─┘     └─┘\n")
        );
    }

    #[test]
    fn with_endpoint_moved_adjusts_attached_offset_on_both_axes_without_clamping() {
        let connector = Shape::Connector {
            from: Endpoint::reference(
                Reference::new(
                    ShapeId::new(NonZeroU16::new(1).unwrap()),
                    Anchor::Top,
                    Delta::ZERO,
                    0,
                ),
                Terminal::Arm,
            ),
            to: Endpoint::absolute(Pos { x: 20, y: 0 }, Direction::Down, Terminal::Arm),
            stroke: light(),
        };

        // Move horizontally and vertically without clamping or orientation gating
        let moved = connector.with_endpoint_moved(End::From, Delta { dx: 15, dy: -8 }, 0);
        let Shape::Connector { ref from, .. } = moved else {
            panic!()
        };
        let EndpointAt::Reference(ref r) = from.at else {
            panic!()
        };
        assert_eq!(r.offset, Delta { dx: 15, dy: -8 });

        // Further adjustment accumulates freely on both axes
        let moved_more = moved.with_endpoint_moved(End::From, Delta { dx: -5, dy: 10 }, 0);
        let Shape::Connector { from, .. } = moved_more else {
            panic!()
        };
        let EndpointAt::Reference(ref r) = from.at else {
            panic!()
        };
        assert_eq!(r.offset, Delta { dx: 10, dy: 2 });
    }

    #[test]
    fn with_endpoint_moved_displaces_detached_endpoint_on_both_axes() {
        let connector = Shape::Connector {
            from: Endpoint::absolute(Pos { x: 5, y: 10 }, Direction::Right, Terminal::Arm),
            to: Endpoint::absolute(Pos { x: 20, y: 30 }, Direction::Left, Terminal::Arm),
            stroke: light(),
        };

        let moved = connector.with_endpoint_moved(End::From, Delta { dx: 2, dy: -3 }, 5);
        let Shape::Connector { from, to, stroke } = moved else {
            panic!()
        };
        assert_eq!(
            from,
            Endpoint::absolute(Pos { x: 7, y: 7 }, Direction::Right, Terminal::Arm)
        );
        assert_eq!(
            to,
            Endpoint::absolute(Pos { x: 20, y: 30 }, Direction::Left, Terminal::Arm)
        );
        assert_eq!(stroke, light());
    }

    #[test]
    fn with_endpoint_moved_adjusts_out_including_negative_values() {
        let connector = Shape::Connector {
            from: Endpoint::reference(
                Reference::new(
                    ShapeId::new(NonZeroU16::new(1).unwrap()),
                    Anchor::Top,
                    Delta::ZERO,
                    0,
                ),
                Terminal::Arm,
            ),
            to: Endpoint::absolute(Pos { x: 20, y: 0 }, Direction::Down, Terminal::Arm),
            stroke: light(),
        };

        // Increment out
        let moved_plus = connector.with_endpoint_moved(End::From, Delta::ZERO, 2);
        let Shape::Connector { from, .. } = moved_plus else {
            panic!()
        };
        let EndpointAt::Reference(ref r) = from.at else {
            panic!()
        };
        assert_eq!(r.out, 2);

        // Negative out is permitted
        let moved_neg = connector.with_endpoint_moved(End::From, Delta::ZERO, -3);
        let Shape::Connector { from, .. } = moved_neg else {
            panic!()
        };
        let EndpointAt::Reference(ref r) = from.at else {
            panic!()
        };
        assert_eq!(r.out, -3);
    }

    #[test]
    fn with_endpoint_reset_clears_offset_and_out_on_targeted_reference_only() {
        let box_id = ShapeId::new(NonZeroU16::new(1).unwrap());
        let connector = Shape::Connector {
            from: Endpoint::reference(
                Reference::new(box_id, Anchor::Top, Delta { dx: 2, dy: 0 }, 3),
                Terminal::Arm,
            ),
            to: Endpoint::reference(
                Reference::new(box_id, Anchor::Left, Delta { dx: 0, dy: -1 }, -2),
                Terminal::Arm,
            ),
            stroke: light(),
        };

        // Reset From
        let reset_from = connector.with_endpoint_reset(End::From);
        let Shape::Connector { from, to, .. } = reset_from else {
            panic!()
        };
        let EndpointAt::Reference(ref r_from) = from.at else {
            panic!()
        };
        let EndpointAt::Reference(ref r_to) = to.at else {
            panic!()
        };
        assert_eq!(r_from.offset, Delta::ZERO);
        assert_eq!(r_from.out, 0);
        assert_eq!(r_to.offset, Delta { dx: 0, dy: -1 });
        assert_eq!(r_to.out, -2);

        // Reset To
        let reset_to = connector.with_endpoint_reset(End::To);
        let Shape::Connector { from, to, .. } = reset_to else {
            panic!()
        };
        let EndpointAt::Reference(ref r_from) = from.at else {
            panic!()
        };
        let EndpointAt::Reference(ref r_to) = to.at else {
            panic!()
        };
        assert_eq!(r_from.offset, Delta { dx: 2, dy: 0 });
        assert_eq!(r_from.out, 3);
        assert_eq!(r_to.offset, Delta::ZERO);
        assert_eq!(r_to.out, 0);

        // Resetting an absolute endpoint is no change
        let absolute_conn = Shape::Connector {
            from: Endpoint::absolute(Pos { x: 1, y: 1 }, Direction::Up, Terminal::Arm),
            to: Endpoint::absolute(Pos { x: 5, y: 5 }, Direction::Down, Terminal::Arm),
            stroke: light(),
        };
        assert_eq!(absolute_conn.with_endpoint_reset(End::From), absolute_conn);
    }

    #[test]
    fn with_endpoint_terminal_sets_targeted_endpoint_terminal_preserving_other_properties() {
        use monospace_core::SymbolStyleName;

        let box_id = ShapeId::new(NonZeroU16::new(1).unwrap());
        let orig_from = Endpoint::reference(
            Reference::new(box_id, Anchor::Top, Delta { dx: 2, dy: 1 }, 3),
            Terminal::Arm,
        );
        let orig_to = Endpoint::absolute(Pos { x: 20, y: 10 }, Direction::Down, Terminal::Arm);
        let connector = Shape::Connector {
            from: orig_from.clone(),
            to: orig_to.clone(),
            stroke: light(),
        };

        let new_from_terminal = Terminal::Symbol {
            style: SymbolStyleName::from("solid"),
        };
        let updated_from = connector.with_endpoint_terminal(End::From, new_from_terminal.clone());
        let Shape::Connector { from, to, .. } = &updated_from else {
            panic!();
        };
        assert_eq!(from.terminal, new_from_terminal);
        let EndpointAt::Reference(ref r) = from.at else {
            panic!();
        };
        assert_eq!(r.offset, Delta { dx: 2, dy: 1 });
        assert_eq!(r.out, 3);
        assert_eq!(r.id, box_id);
        assert_eq!(r.anchor, Anchor::Top);
        assert_eq!(to, &orig_to);

        let new_to_terminal = Terminal::Glyph {
            glyph: Glyph::new("◆").unwrap(),
        };
        let updated_to = connector.with_endpoint_terminal(End::To, new_to_terminal.clone());
        let Shape::Connector { from, to, .. } = &updated_to else {
            panic!();
        };
        assert_eq!(to.terminal, new_to_terminal);
        assert_eq!(
            to.at,
            EndpointAt::Absolute {
                at: Pos { x: 20, y: 10 },
                leaving: Direction::Down,
            }
        );
        assert_eq!(from, &orig_from);
    }

    #[test]
    fn with_endpoint_terminal_on_identical_terminal_produces_equal_shape() {
        let box_id = ShapeId::new(NonZeroU16::new(1).unwrap());
        let connector = Shape::Connector {
            from: Endpoint::reference(
                Reference::new(box_id, Anchor::Top, Delta { dx: 2, dy: 0 }, 1),
                Terminal::Arm,
            ),
            to: Endpoint::absolute(Pos { x: 10, y: 5 }, Direction::Right, Terminal::Arm),
            stroke: light(),
        };

        assert_eq!(
            connector.with_endpoint_terminal(End::From, Terminal::Arm),
            connector
        );
        assert_eq!(
            connector.with_endpoint_terminal(End::To, Terminal::Arm),
            connector
        );
    }

    #[test]
    fn with_endpoint_terminal_on_non_connector_returns_shape_unchanged() {
        let box_shape = Shape::Box {
            at: Pos { x: 0, y: 0 },
            size: Size {
                width: 10,
                height: 5,
            },
            stroke: light(),
            fill: None,
            text: None,
        };
        let line_shape = Shape::Line {
            at: Pos { x: 0, y: 0 },
            len: 10,
            orientation: Orientation::Horizontal,
            stroke: light(),
        };

        assert_eq!(
            box_shape.with_endpoint_terminal(End::From, Terminal::Arm),
            box_shape
        );
        assert_eq!(
            box_shape.with_endpoint_terminal(End::To, Terminal::Arm),
            box_shape
        );
        assert_eq!(
            line_shape.with_endpoint_terminal(End::From, Terminal::Arm),
            line_shape
        );
        assert_eq!(
            line_shape.with_endpoint_terminal(End::To, Terminal::Arm),
            line_shape
        );
    }

    #[test]
    fn with_endpoint_detached_freezes_reference_at_resolved_pos_and_anchor_leaving() {
        use monospace_core::SymbolStyleName;

        let mut diagram = Diagram::new();
        let box_shape = Shape::Box {
            at: Pos { x: 10, y: 10 },
            size: Size {
                width: 8,
                height: 4,
            },
            stroke: light(),
            fill: None,
            text: None,
        };
        let (d, box_id) = diagram.add(box_shape);
        diagram = d;

        let offset = Delta { dx: 1, dy: 2 };
        let out = 3;
        let arm_terminal = Terminal::Arm;
        let symbol_terminal = Terminal::Symbol {
            style: SymbolStyleName::from("solid"),
        };

        let arm_ref_endpoint = Endpoint::reference(
            Reference::new(box_id, Anchor::Right, offset, out),
            arm_terminal.clone(),
        );
        let symbol_ref_endpoint = Endpoint::reference(
            Reference::new(box_id, Anchor::Right, offset, out),
            symbol_terminal.clone(),
        );

        let resolved_arm_pos = arm_ref_endpoint.resolve(&diagram).unwrap();
        let resolved_symbol_pos = symbol_ref_endpoint.resolve(&diagram).unwrap();

        assert_eq!(resolved_symbol_pos.x, resolved_arm_pos.x + 1);
        assert_eq!(resolved_symbol_pos.y, resolved_arm_pos.y);

        let connector = Shape::Connector {
            from: arm_ref_endpoint.clone(),
            to: symbol_ref_endpoint.clone(),
            stroke: light(),
        };

        let detached_from = connector.with_endpoint_detached(End::From, &diagram);
        match detached_from {
            Shape::Connector { from, to, stroke } => {
                assert_eq!(
                    from,
                    Endpoint::absolute(resolved_arm_pos, Direction::Right, arm_terminal)
                );
                assert_eq!(to, symbol_ref_endpoint);
                assert_eq!(stroke, light());
            }
            _ => unreachable!(),
        }

        let detached_to = connector.with_endpoint_detached(End::To, &diagram);
        match detached_to {
            Shape::Connector { from, to, stroke } => {
                assert_eq!(from, arm_ref_endpoint);
                assert_eq!(
                    to,
                    Endpoint::absolute(resolved_symbol_pos, Direction::Right, symbol_terminal)
                );
                assert_eq!(stroke, light());
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn with_endpoint_detached_on_absolute_or_unresolved_or_non_connector_is_unchanged() {
        let diagram = Diagram::new();
        let missing_id = ShapeId::new(NonZeroU16::new(99).unwrap());

        let connector = Shape::Connector {
            from: Endpoint::absolute(Pos { x: 5, y: 5 }, Direction::Up, Terminal::Arm),
            to: Endpoint::reference(
                Reference::new(missing_id, Anchor::Left, Delta::ZERO, 0),
                Terminal::Arm,
            ),
            stroke: light(),
        };

        assert_eq!(
            connector.with_endpoint_detached(End::From, &diagram),
            connector
        );

        assert_eq!(
            connector.with_endpoint_detached(End::To, &diagram),
            connector
        );

        let box_shape = Shape::Box {
            at: Pos { x: 0, y: 0 },
            size: Size {
                width: 10,
                height: 5,
            },
            stroke: light(),
            fill: None,
            text: None,
        };
        assert_eq!(
            box_shape.with_endpoint_detached(End::From, &diagram),
            box_shape
        );
        assert_eq!(
            box_shape.with_endpoint_detached(End::To, &diagram),
            box_shape
        );
    }

    #[test]
    fn with_endpoint_attached_replaces_a_detached_endpoint_and_preserves_its_terminal() {
        use monospace_core::SymbolStyleName;

        let mut diagram = Diagram::new();
        let box_shape = Shape::Box {
            at: Pos { x: 10, y: 10 },
            size: Size {
                width: 8,
                height: 4,
            },
            stroke: light(),
            fill: None,
            text: None,
        };
        let (d, box_id) = diagram.add(box_shape);
        diagram = d;

        let custom_terminal = Terminal::Symbol {
            style: SymbolStyleName::from("solid"),
        };
        let detached_endpoint =
            Endpoint::absolute(Pos { x: 5, y: 5 }, Direction::Left, custom_terminal.clone());
        let other_endpoint =
            Endpoint::absolute(Pos { x: 20, y: 20 }, Direction::Right, Terminal::Arm);

        let connector = Shape::Connector {
            from: detached_endpoint.clone(),
            to: other_endpoint.clone(),
            stroke: light(),
        };

        let target_ref = Reference::new(box_id, Anchor::Top, Delta { dx: 1, dy: 2 }, 3);

        let attached_from = connector.with_endpoint_attached(End::From, target_ref, &diagram);
        match attached_from {
            Shape::Connector { from, to, stroke } => {
                assert_eq!(
                    from,
                    Endpoint::reference(target_ref, custom_terminal.clone())
                );
                assert_eq!(to, other_endpoint);
                assert_eq!(stroke, light());
            }
            _ => unreachable!(),
        }

        let attached_to = connector.with_endpoint_attached(End::To, target_ref, &diagram);
        match attached_to {
            Shape::Connector { from, to, stroke } => {
                assert_eq!(from, detached_endpoint);
                assert_eq!(to, Endpoint::reference(target_ref, Terminal::Arm));
                assert_eq!(stroke, light());
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn with_endpoint_attached_derives_leaving_from_the_anchor() {
        let mut diagram = Diagram::new();
        let (d, box_id) = diagram.add(Shape::Box {
            at: Pos { x: 0, y: 0 },
            size: Size {
                width: 10,
                height: 10,
            },
            stroke: light(),
            fill: None,
            text: None,
        });
        diagram = d;

        for (anchor, expected_leaving) in [
            (Anchor::Top, Direction::Up),
            (Anchor::Right, Direction::Right),
            (Anchor::Bottom, Direction::Down),
            (Anchor::Left, Direction::Left),
        ] {
            let connector = Shape::Connector {
                from: Endpoint::absolute(Pos { x: 5, y: 5 }, Direction::Down, Terminal::Arm),
                to: Endpoint::absolute(Pos { x: 20, y: 20 }, Direction::Up, Terminal::Arm),
                stroke: light(),
            };
            let reference = Reference::new(box_id, anchor, Delta::ZERO, 0);
            let attached = connector.with_endpoint_attached(End::From, reference, &diagram);
            let Shape::Connector { from, .. } = attached else {
                unreachable!()
            };
            assert_eq!(from.leaving(), expected_leaving);
            assert_eq!(from.at.leaving(), expected_leaving);
        }
    }

    #[test]
    fn with_endpoint_attached_on_a_line_target_uses_its_anchor() {
        let mut diagram = Diagram::new();
        let (d, line_id) = diagram.add(Shape::Line {
            at: Pos { x: 4, y: 4 },
            len: 12,
            orientation: Orientation::Horizontal,
            stroke: light(),
        });
        diagram = d;

        let to_endpoint = Endpoint::absolute(Pos { x: 10, y: 10 }, Direction::Down, Terminal::Arm);
        let connector = Shape::Connector {
            from: Endpoint::absolute(Pos { x: 0, y: 0 }, Direction::Up, Terminal::Arm),
            to: to_endpoint.clone(),
            stroke: light(),
        };

        let target_ref = Reference::new(line_id, Anchor::Bottom, Delta::ZERO, 0);
        let attached = connector.with_endpoint_attached(End::From, target_ref, &diagram);

        match attached {
            Shape::Connector { from, to, stroke } => {
                assert_eq!(from, Endpoint::reference(target_ref, Terminal::Arm));
                assert_eq!(from.resolve(&diagram), Some(Pos { x: 9, y: 4 }));
                assert_eq!(to, to_endpoint);
                assert_eq!(stroke, light());
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn with_endpoint_attached_on_an_attached_endpoint_replaces_the_reference() {
        let mut diagram = Diagram::new();
        let (d1, box1) = diagram.add(Shape::Box {
            at: Pos { x: 0, y: 0 },
            size: Size {
                width: 6,
                height: 4,
            },
            stroke: light(),
            fill: None,
            text: None,
        });
        let (d2, box2) = d1.add(Shape::Box {
            at: Pos { x: 20, y: 0 },
            size: Size {
                width: 6,
                height: 4,
            },
            stroke: light(),
            fill: None,
            text: None,
        });
        diagram = d2;

        let already_held = Reference::new(box1, Anchor::Right, Delta { dx: 2, dy: 1 }, 4);
        let attached_endpoint = Endpoint::reference(already_held, Terminal::Arm);
        let connector = Shape::Connector {
            from: attached_endpoint.clone(),
            to: attached_endpoint.clone(),
            stroke: light(),
        };

        let target_ref = Reference::new(box2, Anchor::Left, Delta::ZERO, 0);
        assert_eq!(
            connector.with_endpoint_attached(End::From, target_ref, &diagram),
            Shape::Connector {
                from: Endpoint::reference(target_ref, Terminal::Arm),
                to: attached_endpoint.clone(),
                stroke: light(),
            },
            "re-attaching replaces the target, anchor, offset and out"
        );
        assert_eq!(
            connector.with_endpoint_attached(End::To, target_ref, &diagram),
            Shape::Connector {
                from: attached_endpoint,
                to: Endpoint::reference(target_ref, Terminal::Arm),
                stroke: light(),
            }
        );
        assert_eq!(
            connector.with_endpoint_attached(End::From, already_held, &diagram),
            connector,
            "attaching to the reference it already holds is unchanged"
        );
    }

    #[test]
    fn with_endpoint_attached_on_a_missing_or_connector_target_is_unchanged() {
        let mut diagram = Diagram::new();
        let (d, other_connector_id) = diagram.add(Shape::Connector {
            from: Endpoint::absolute(Pos { x: 0, y: 0 }, Direction::Right, Terminal::Arm),
            to: Endpoint::absolute(Pos { x: 5, y: 5 }, Direction::Left, Terminal::Arm),
            stroke: light(),
        });
        diagram = d;

        let connector = Shape::Connector {
            from: Endpoint::absolute(Pos { x: 1, y: 1 }, Direction::Right, Terminal::Arm),
            to: Endpoint::absolute(Pos { x: 6, y: 6 }, Direction::Left, Terminal::Arm),
            stroke: light(),
        };

        let missing_id = ShapeId::new(NonZeroU16::new(99).unwrap());
        let missing_ref = Reference::new(missing_id, Anchor::Top, Delta::ZERO, 0);
        let connector_ref = Reference::new(other_connector_id, Anchor::Top, Delta::ZERO, 0);

        assert_eq!(
            connector.with_endpoint_attached(End::From, missing_ref, &diagram),
            connector
        );
        assert_eq!(
            connector.with_endpoint_attached(End::To, missing_ref, &diagram),
            connector
        );
        assert_eq!(
            connector.with_endpoint_attached(End::From, connector_ref, &diagram),
            connector
        );
        assert_eq!(
            connector.with_endpoint_attached(End::To, connector_ref, &diagram),
            connector
        );
    }

    /// A connector whose endpoint holds a reference to a figure the diagram does not hold can be
    /// re-attached to a valid target: the dangling reference is replaced like any other, keeping
    /// the terminal and the other endpoint.
    #[test]
    fn with_endpoint_attached_re_attaches_a_broken_reference_to_a_valid_target() {
        let (diagram, box_id) = Diagram::new().add(box_at(0));
        let missing = ShapeId::new(NonZeroU16::new(99).expect("no test names zero"));
        let dangling = Reference::new(missing, Anchor::Right, Delta { dx: 1, dy: 1 }, 2);
        let terminal = Terminal::Symbol {
            style: monospace_core::SymbolStyleName::from("solid"),
        };
        let other_end = Endpoint::absolute(Pos { x: 20, y: 20 }, Direction::Left, Terminal::Arm);
        let connector = Shape::Connector {
            from: Endpoint::reference(dangling, terminal.clone()),
            to: other_end.clone(),
            stroke: light(),
        };
        let target_ref = Reference::new(box_id, Anchor::Bottom, Delta::ZERO, 0);

        assert_eq!(
            connector.with_endpoint_attached(End::From, target_ref, &diagram),
            Shape::Connector {
                from: Endpoint::reference(target_ref, terminal),
                to: other_end,
                stroke: light(),
            }
        );
    }

    /// An already-attached reference survives an attempt to re-attach it to a missing figure or to
    /// a connector, on either end.
    #[test]
    fn with_endpoint_attached_preserves_an_attached_reference_for_a_missing_or_connector_target() {
        let (diagram, box_id) = Diagram::new().add(box_at(0));
        let (diagram, other_connector_id) = diagram.add(Shape::Connector {
            from: Endpoint::absolute(Pos { x: 0, y: 4 }, Direction::Right, Terminal::Arm),
            to: Endpoint::absolute(Pos { x: 5, y: 4 }, Direction::Left, Terminal::Arm),
            stroke: light(),
        });
        let held_from = Reference::new(box_id, Anchor::Right, Delta { dx: 1, dy: 0 }, 2);
        let held_to = Reference::new(box_id, Anchor::Left, Delta { dx: -1, dy: 0 }, 3);
        let connector = Shape::Connector {
            from: Endpoint::reference(held_from, Terminal::Arm),
            to: Endpoint::reference(held_to, Terminal::Arm),
            stroke: light(),
        };
        let missing = ShapeId::new(NonZeroU16::new(99).expect("no test names zero"));
        let missing_ref = Reference::new(missing, Anchor::Top, Delta::ZERO, 0);
        let connector_ref = Reference::new(other_connector_id, Anchor::Top, Delta::ZERO, 0);

        for reference in [missing_ref, connector_ref] {
            assert_eq!(
                connector.with_endpoint_attached(End::From, reference, &diagram),
                connector,
                "the held from reference is preserved"
            );
            assert_eq!(
                connector.with_endpoint_attached(End::To, reference, &diagram),
                connector,
                "the held to reference is preserved"
            );
        }
    }

    #[test]
    fn with_endpoint_attached_on_non_connector_is_unchanged() {
        let mut diagram = Diagram::new();
        let (d, box_id) = diagram.add(Shape::Box {
            at: Pos { x: 0, y: 0 },
            size: Size {
                width: 10,
                height: 5,
            },
            stroke: light(),
            fill: None,
            text: None,
        });
        diagram = d;

        let target_ref = Reference::new(box_id, Anchor::Top, Delta::ZERO, 0);

        let box_shape = Shape::Box {
            at: Pos { x: 1, y: 1 },
            size: Size {
                width: 4,
                height: 4,
            },
            stroke: light(),
            fill: None,
            text: None,
        };
        assert_eq!(
            box_shape.with_endpoint_attached(End::From, target_ref, &diagram),
            box_shape
        );
        assert_eq!(
            box_shape.with_endpoint_attached(End::To, target_ref, &diagram),
            box_shape
        );

        let line_shape = Shape::Line {
            at: Pos { x: 2, y: 2 },
            len: 5,
            orientation: Orientation::Horizontal,
            stroke: light(),
        };
        assert_eq!(
            line_shape.with_endpoint_attached(End::From, target_ref, &diagram),
            line_shape
        );
        assert_eq!(
            line_shape.with_endpoint_attached(End::To, target_ref, &diagram),
            line_shape
        );
    }

    #[test]
    fn with_endpoint_attached_is_idempotent() {
        let mut diagram = Diagram::new();
        let (d1, box1) = diagram.add(Shape::Box {
            at: Pos { x: 0, y: 0 },
            size: Size {
                width: 8,
                height: 4,
            },
            stroke: light(),
            fill: None,
            text: None,
        });
        let (d2, box2) = d1.add(Shape::Box {
            at: Pos { x: 20, y: 0 },
            size: Size {
                width: 8,
                height: 4,
            },
            stroke: light(),
            fill: None,
            text: None,
        });
        diagram = d2;

        let connector = Shape::Connector {
            from: Endpoint::absolute(Pos { x: 5, y: 5 }, Direction::Right, Terminal::Arm),
            to: Endpoint::absolute(Pos { x: 15, y: 5 }, Direction::Left, Terminal::Arm),
            stroke: light(),
        };

        let ref1 = Reference::new(box1, Anchor::Right, Delta::ZERO, 0);
        let ref2 = Reference::new(box2, Anchor::Left, Delta::ZERO, 0);

        let attached_once = connector.with_endpoint_attached(End::From, ref1, &diagram);
        let attached_twice = attached_once.with_endpoint_attached(End::From, ref1, &diagram);
        assert_eq!(attached_once, attached_twice);

        // Re-attaching to a different reference replaces the endpoint, and attaching to that same
        // reference again leaves it unchanged.
        let reattached = attached_once.with_endpoint_attached(End::From, ref2, &diagram);
        assert_eq!(
            reattached,
            Shape::Connector {
                from: Endpoint::reference(ref2, Terminal::Arm),
                to: Endpoint::absolute(Pos { x: 15, y: 5 }, Direction::Left, Terminal::Arm),
                stroke: light(),
            }
        );
        assert_eq!(
            reattached.with_endpoint_attached(End::From, ref2, &diagram),
            reattached
        );
    }

    #[test]
    fn with_endpoint_leaving_updates_detached_endpoint_and_ignores_attached_or_non_connector() {
        let box_id = ShapeId::new(NonZeroU16::new(1).unwrap());
        let attached_endpoint = Endpoint::reference(
            Reference::new(box_id, Anchor::Left, Delta::ZERO, 0),
            Terminal::Arm,
        );
        let detached_endpoint =
            Endpoint::absolute(Pos { x: 10, y: 5 }, Direction::Right, Terminal::Arm);

        let connector = Shape::Connector {
            from: detached_endpoint.clone(),
            to: attached_endpoint.clone(),
            stroke: light(),
        };

        // Updating leaving on detached From updates leaving and preserves pos & terminal
        let updated_from = connector.with_endpoint_leaving(End::From, Direction::Down);
        match updated_from {
            Shape::Connector { from, to, stroke } => {
                assert_eq!(
                    from,
                    Endpoint::absolute(Pos { x: 10, y: 5 }, Direction::Down, Terminal::Arm)
                );
                assert_eq!(to, attached_endpoint);
                assert_eq!(stroke, light());
            }
            _ => unreachable!(),
        }

        // Updating to identical leaving returns equal shape
        assert_eq!(
            connector.with_endpoint_leaving(End::From, Direction::Right),
            connector
        );

        // Updating attached endpoint (To) ignores update and returns unchanged
        assert_eq!(
            connector.with_endpoint_leaving(End::To, Direction::Up),
            connector
        );

        // Updating detached To
        let connector2 = Shape::Connector {
            from: attached_endpoint.clone(),
            to: detached_endpoint.clone(),
            stroke: light(),
        };
        let updated_to = connector2.with_endpoint_leaving(End::To, Direction::Left);
        match updated_to {
            Shape::Connector { from, to, stroke } => {
                assert_eq!(from, attached_endpoint);
                assert_eq!(
                    to,
                    Endpoint::absolute(Pos { x: 10, y: 5 }, Direction::Left, Terminal::Arm)
                );
                assert_eq!(stroke, light());
            }
            _ => unreachable!(),
        }

        // Non-connector shapes return unchanged
        let box_shape = Shape::Box {
            at: Pos { x: 0, y: 0 },
            size: Size {
                width: 10,
                height: 5,
            },
            stroke: light(),
            fill: None,
            text: None,
        };
        assert_eq!(
            box_shape.with_endpoint_leaving(End::From, Direction::Up),
            box_shape
        );
        assert_eq!(
            box_shape.with_endpoint_leaving(End::To, Direction::Up),
            box_shape
        );
    }

    /// Rule 2 of #473: `with_renamed_references` renames connector reference endpoints
    /// simultaneously (first matching pair, never re-looking up replacements), preserves
    /// unlisted targets, fixed endpoints, anchors, offsets, `out`, terminals and stroke, and
    /// leaves boxes and lines unchanged.
    #[test]
    fn with_renamed_references_applies_simultaneous_first_match_and_preserves_other_fields() {
        let id = |n: u16| ShapeId::new(NonZeroU16::new(n).unwrap());

        // Overlapping pairs (1 -> 3, 3 -> 4) and repeated key (1 -> 99 after 1 -> 3):
        // 1 must become 3 (not 4 and not 99), 3 must become 4.
        let connector = Shape::Connector {
            from: Endpoint::reference(
                Reference::new(id(1), Anchor::Right, Delta { dx: 1, dy: -2 }, 3),
                Terminal::Symbol {
                    style: monospace_core::SymbolStyleName::from("solid"),
                },
            ),
            to: Endpoint::reference(
                Reference::new(id(3), Anchor::Left, Delta { dx: -1, dy: 2 }, -1),
                Terminal::Arm,
            ),
            stroke: Stroke::from("double"),
        };
        let mapping = [(id(1), id(3)), (id(3), id(4)), (id(1), id(99))];
        let renamed = connector.with_renamed_references(&mapping);
        assert_eq!(
            renamed,
            Shape::Connector {
                from: Endpoint::reference(
                    Reference::new(id(3), Anchor::Right, Delta { dx: 1, dy: -2 }, 3),
                    Terminal::Symbol {
                        style: monospace_core::SymbolStyleName::from("solid"),
                    },
                ),
                to: Endpoint::reference(
                    Reference::new(id(4), Anchor::Left, Delta { dx: -1, dy: 2 }, -1),
                    Terminal::Arm,
                ),
                stroke: Stroke::from("double"),
            }
        );

        // Unlisted reference target and fixed absolute endpoint both stay untouched.
        let mixed = Shape::Connector {
            from: Endpoint::reference(
                Reference::new(id(7), Anchor::Top, Delta::ZERO, 2),
                Terminal::Arm,
            ),
            to: Endpoint::absolute(Pos { x: 10, y: 5 }, Direction::Down, Terminal::Arm),
            stroke: light(),
        };
        assert_eq!(mixed.with_renamed_references(&mapping), mixed);

        // Boxes and lines come back unchanged.
        let box_shape = Shape::Box {
            at: Pos { x: 1, y: 2 },
            size: Size {
                width: 6,
                height: 3,
            },
            stroke: light(),
            fill: None,
            text: None,
        };
        let line_shape = Shape::Line {
            at: Pos { x: 0, y: 0 },
            len: 4,
            orientation: Orientation::Horizontal,
            stroke: light(),
        };
        assert_eq!(box_shape.with_renamed_references(&mapping), box_shape);
        assert_eq!(line_shape.with_renamed_references(&mapping), line_shape);
    }

    /// Setting an absolute endpoint replaces its point and keeps its current leaving direction when
    /// `leaving` is `None`, while an explicit `leaving` replaces the direction.
    #[test]
    fn with_endpoint_point_sets_an_absolute_endpoint() {
        let glyph = Terminal::Glyph {
            glyph: Glyph::new("▶").expect("one glyph"),
        };
        let connector = Shape::Connector {
            from: Endpoint::absolute(Pos { x: 2, y: 3 }, Direction::Right, Terminal::Arm),
            to: Endpoint::absolute(Pos { x: 8, y: 3 }, Direction::Left, glyph.clone()),
            stroke: light(),
        };
        let at = Pos { x: 4, y: 5 };

        assert_eq!(
            connector.with_endpoint_point(End::From, at, None),
            Shape::Connector {
                from: Endpoint::absolute(at, Direction::Right, Terminal::Arm),
                to: Endpoint::absolute(Pos { x: 8, y: 3 }, Direction::Left, glyph.clone()),
                stroke: light(),
            },
            "the from end keeps its leaving direction and the to end is untouched"
        );
        assert_eq!(
            connector.with_endpoint_point(End::To, at, Some(Direction::Up)),
            Shape::Connector {
                from: Endpoint::absolute(Pos { x: 2, y: 3 }, Direction::Right, Terminal::Arm),
                to: Endpoint::absolute(at, Direction::Up, glyph),
                stroke: light(),
            }
        );
    }

    /// Setting an attached endpoint to a point converts it into an absolute one, preserving its
    /// terminal and the other endpoint; with `leaving` absent it takes the anchor's leaving
    /// direction, which needs no diagram and so rescues even a broken reference.
    #[test]
    fn with_endpoint_point_converts_a_reference_and_derives_leaving_from_its_anchor() {
        let symbol = Terminal::Symbol {
            style: monospace_core::SymbolStyleName::from("solid"),
        };
        let (diagram, box_id) = Diagram::new().add(box_at(0));
        let attached = Endpoint::reference(
            Reference::new(box_id, Anchor::Bottom, Delta { dx: 1, dy: 1 }, 2),
            symbol.clone(),
        );
        let connector = Shape::Connector {
            from: attached.clone(),
            to: Endpoint::absolute(Pos { x: 8, y: 3 }, Direction::Left, Terminal::Arm),
            stroke: light(),
        };
        let at = Pos { x: 4, y: 5 };

        assert_eq!(
            connector.with_endpoint_point(End::From, at, None),
            Shape::Connector {
                from: Endpoint::absolute(at, Direction::Down, symbol.clone()),
                to: Endpoint::absolute(Pos { x: 8, y: 3 }, Direction::Left, Terminal::Arm),
                stroke: light(),
            }
        );
        assert_eq!(
            connector.with_endpoint_point(End::From, at, Some(Direction::Left)),
            Shape::Connector {
                from: Endpoint::absolute(at, Direction::Left, symbol.clone()),
                to: Endpoint::absolute(Pos { x: 8, y: 3 }, Direction::Left, Terminal::Arm),
                stroke: light(),
            }
        );

        // Converting to the very cell the reference resolved to still changes the shape, because
        // a reference and a point are different positions.
        let resolved = attached
            .resolve(&diagram)
            .expect("the reference names a box side");
        assert_ne!(
            connector.with_endpoint_point(End::From, resolved, None),
            connector
        );

        // A reference to an identity the diagram does not hold is rescued all the same.
        let missing = ShapeId::new(NonZeroU16::new(99).expect("no test names zero"));
        let broken = Shape::Connector {
            from: Endpoint::reference(
                Reference::new(missing, Anchor::Top, Delta::ZERO, 0),
                Terminal::Arm,
            ),
            to: Endpoint::absolute(Pos { x: 8, y: 3 }, Direction::Left, Terminal::Arm),
            stroke: light(),
        };
        assert_eq!(
            broken.with_endpoint_point(End::From, at, None),
            Shape::Connector {
                from: Endpoint::absolute(at, Direction::Up, Terminal::Arm),
                to: Endpoint::absolute(Pos { x: 8, y: 3 }, Direction::Left, Terminal::Arm),
                stroke: light(),
            }
        );
    }

    /// A box and a line have no endpoints to set, so they come back unchanged.
    #[test]
    fn with_endpoint_point_on_a_box_or_line_is_unchanged() {
        let at = Pos { x: 1, y: 1 };

        assert_eq!(
            box_at(0).with_endpoint_point(End::From, at, Some(Direction::Up)),
            box_at(0)
        );
        assert_eq!(
            line_at(0).with_endpoint_point(End::To, at, None),
            line_at(0)
        );
    }

    /// A box answers its four anchors in the canonical `[Top, Right, Bottom, Left]` order, each
    /// paired with the leaving direction of its own side.
    ///
    /// The cells are the side centers `position.rs` already pins, and the direction is
    /// `Anchor::leaving()`, so this holds the ordering and the pairing rather than a second
    /// derivation of either.
    #[test]
    fn a_box_answers_its_four_anchors_in_canonical_order() {
        let the_box = Shape::Box {
            at: Pos { x: 0, y: 0 },
            size: Size {
                width: 4,
                height: 3,
            },
            stroke: light(),
            fill: None,
            text: None,
        };

        assert_eq!(
            the_box.anchors(),
            Some([
                ResolvedAnchor {
                    anchor: Anchor::Top,
                    cell: Pos { x: 1, y: 0 },
                    leaving: Direction::Up,
                },
                ResolvedAnchor {
                    anchor: Anchor::Right,
                    cell: Pos { x: 3, y: 1 },
                    leaving: Direction::Right,
                },
                ResolvedAnchor {
                    anchor: Anchor::Bottom,
                    cell: Pos { x: 1, y: 2 },
                    leaving: Direction::Down,
                },
                ResolvedAnchor {
                    anchor: Anchor::Left,
                    cell: Pos { x: 0, y: 1 },
                    leaving: Direction::Left,
                },
            ])
        );
    }

    /// A line answers the same four anchors in both orientations, and a connector answers none.
    ///
    /// Both orientations because a horizontal line puts its top and bottom centers on one cell
    /// while a vertical one puts its left and right centers there, and the canonical order is a
    /// list position rather than a coordinate sort.
    #[test]
    fn a_line_answers_its_four_anchors_and_a_connector_answers_none() {
        let horizontal = Shape::Line {
            at: Pos { x: 0, y: 0 },
            len: 5,
            orientation: Orientation::Horizontal,
            stroke: light(),
        };
        let vertical = Shape::Line {
            at: Pos { x: 0, y: 0 },
            len: 5,
            orientation: Orientation::Vertical,
            stroke: light(),
        };
        let cells = |shape: &Shape| {
            shape
                .anchors()
                .expect("a line answers all four anchors")
                .map(|resolved| (resolved.anchor, resolved.cell, resolved.leaving))
        };

        assert_eq!(
            cells(&horizontal),
            [
                (Anchor::Top, Pos { x: 2, y: 0 }, Direction::Up),
                (Anchor::Right, Pos { x: 4, y: 0 }, Direction::Right),
                (Anchor::Bottom, Pos { x: 2, y: 0 }, Direction::Down),
                (Anchor::Left, Pos { x: 0, y: 0 }, Direction::Left),
            ]
        );
        assert_eq!(
            cells(&vertical),
            [
                (Anchor::Top, Pos { x: 0, y: 0 }, Direction::Up),
                (Anchor::Right, Pos { x: 0, y: 2 }, Direction::Right),
                (Anchor::Bottom, Pos { x: 0, y: 4 }, Direction::Down),
                (Anchor::Left, Pos { x: 0, y: 2 }, Direction::Left),
            ]
        );
        assert_eq!(connector(Terminal::Arm, Terminal::Arm).anchors(), None);
    }

    /// Degenerate boxes and zero-length lines answer all four anchors without panicking, collapsing
    /// every side onto the figure's origin.
    #[test]
    fn degenerate_boxes_and_zero_length_lines_answer_their_anchors() {
        let expected = [
            (Anchor::Top, Pos { x: 2, y: 3 }, Direction::Up),
            (Anchor::Right, Pos { x: 2, y: 3 }, Direction::Right),
            (Anchor::Bottom, Pos { x: 2, y: 3 }, Direction::Down),
            (Anchor::Left, Pos { x: 2, y: 3 }, Direction::Left),
        ];
        let cells = |shape: &Shape| {
            shape
                .anchors()
                .expect("a box or a line answers all four anchors")
                .map(|resolved| (resolved.anchor, resolved.cell, resolved.leaving))
        };

        for size in [
            Size {
                width: 0,
                height: 0,
            },
            Size {
                width: 1,
                height: 1,
            },
        ] {
            let shape = Shape::Box {
                at: Pos { x: 2, y: 3 },
                size,
                stroke: light(),
                fill: None,
                text: None,
            };
            assert_eq!(cells(&shape), expected, "{size:?} box");
        }

        for orientation in [Orientation::Horizontal, Orientation::Vertical] {
            let shape = Shape::Line {
                at: Pos { x: 2, y: 3 },
                len: 0,
                orientation,
                stroke: light(),
            };
            assert_eq!(cells(&shape), expected, "zero-length {orientation:?} line");
        }
    }

    /// Anchors near `i16::MAX` saturate instead of wrapping into negative coordinates.
    #[test]
    fn anchors_near_i16_max_saturate() {
        let shape = Shape::Box {
            at: Pos {
                x: i16::MAX - 1,
                y: i16::MAX - 1,
            },
            size: Size {
                width: 4,
                height: 3,
            },
            stroke: light(),
            fill: None,
            text: None,
        };
        let cells = shape
            .anchors()
            .expect("a box answers all four anchors")
            .map(|resolved| resolved.cell);

        assert_eq!(
            cells,
            [
                Pos {
                    x: i16::MAX,
                    y: i16::MAX - 1,
                },
                Pos {
                    x: i16::MAX,
                    y: i16::MAX,
                },
                Pos {
                    x: i16::MAX,
                    y: i16::MAX,
                },
                Pos {
                    x: i16::MAX - 1,
                    y: i16::MAX,
                },
            ]
        );
    }

    /// An absolute endpoint resolves to its own point, with no anchor cell, and keeps its leaving
    /// direction — it asks the diagram nothing.
    #[test]
    fn an_absolute_endpoint_resolves_to_its_point_with_no_anchor_cell() {
        let endpoint = Endpoint::absolute(Pos { x: 2, y: 7 }, Direction::Left, Terminal::Arm);

        assert_eq!(
            endpoint.resolve_geometry(&Diagram::new()),
            Some(ResolvedEndpoint {
                terminal_cell: Pos { x: 2, y: 7 },
                anchor_cell: None,
                leaving: Direction::Left,
            })
        );
    }

    /// A reference endpoint reports the base anchor cell apart from the terminal cell, and the
    /// terminal cell includes the offset and the effective outward count: `+0` for `Arm` and `+1`
    /// for `Symbol` and `Glyph`.
    ///
    /// The `anchor_cell` stays the bare side center in every case, which is the difference a
    /// caller reads to decide whether to highlight the anchor separately.
    #[test]
    fn a_reference_endpoint_resolves_with_anchor_and_terminal_cells() {
        let (diagram, id) = Diagram::new().add(Shape::Box {
            at: Pos { x: 0, y: 0 },
            size: Size {
                width: 4,
                height: 3,
            },
            stroke: light(),
            fill: None,
            text: None,
        });
        let right = |terminal| {
            Endpoint::reference(Reference::new(id, Anchor::Right, Delta::ZERO, 0), terminal)
        };
        let side = Pos { x: 3, y: 1 };

        assert_eq!(
            right(Terminal::Arm).resolve_geometry(&diagram),
            Some(ResolvedEndpoint {
                terminal_cell: side,
                anchor_cell: Some(side),
                leaving: Direction::Right,
            })
        );
        assert_eq!(
            right(Terminal::Symbol {
                style: monospace_core::SymbolStyleName::from("solid"),
            })
            .resolve_geometry(&diagram),
            Some(ResolvedEndpoint {
                terminal_cell: Pos { x: 4, y: 1 },
                anchor_cell: Some(side),
                leaving: Direction::Right,
            })
        );
        assert_eq!(
            right(Terminal::Glyph {
                glyph: Glyph::new("▲").expect("one glyph"),
            })
            .resolve_geometry(&diagram),
            Some(ResolvedEndpoint {
                terminal_cell: Pos { x: 4, y: 1 },
                anchor_cell: Some(side),
                leaving: Direction::Right,
            })
        );

        let from_the_bottom = Endpoint::reference(
            Reference::new(id, Anchor::Bottom, Delta { dx: 1, dy: 2 }, 3),
            Terminal::Arm,
        );
        assert_eq!(
            from_the_bottom.resolve_geometry(&diagram),
            Some(ResolvedEndpoint {
                terminal_cell: Pos { x: 2, y: 7 },
                anchor_cell: Some(Pos { x: 1, y: 2 }),
                leaving: Direction::Down,
            })
        );
    }

    /// A reference to a missing identity or to a connector resolves to `None`, the same answer
    /// `Endpoint::resolve` gives: nothing hangs from a figure that answers no anchor.
    #[test]
    fn an_unresolvable_reference_endpoint_answers_no_geometry() {
        let (diagram, box_id) = Diagram::new().add(box_at(0));
        let (diagram, connector_id) = diagram.add(hanging_from(box_id));
        let missing = ShapeId::new(NonZeroU16::new(99).expect("no test names zero"));

        for target in [missing, connector_id] {
            let endpoint = Endpoint::reference(
                Reference::new(target, Anchor::Right, Delta::ZERO, 0),
                Terminal::Arm,
            );
            assert_eq!(endpoint.resolve_geometry(&diagram), None, "{target:?}");
        }
    }
}
