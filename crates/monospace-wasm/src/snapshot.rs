//! Converts the public diagram model back into the shared description DTOs.
//!
//! # Design notes
//!
//! A snapshot reads stored shapes, not their rendered positions. In particular a
//! reference stores a target and a raw gap, not a resolved point or effective gap.
//! This keeps forward and dangling references and lets the same DTO reopen them.
//! The file writer is the oracle for the wire spelling; neither writer calls the other.

use monospace_core::{
    Direction, Glyph, Orientation as CoreOrientation, Terminal as CoreTerminal, Text,
};
use monospace_diagram::{Anchor, Endpoint as DiagramEndpoint, EndpointAt, Shape as DiagramShape};
use monospace_editing::Session;
use serde::{Serialize, Serializer};

use super::{
    AnchorDescription, At, Description, Endpoint, Leaving, OffsetDescription, Orientation,
    PosDescription, ShapeEntry, ShapeInput, SizeDescription, Terminal, nonzero_ordinal_of,
};

/// The stored diagram, in drawing order and with its current numbering intact.
pub(super) fn describe_session(session: &Session) -> Description {
    let diagram = session.diagram();
    Description {
        next_id: diagram.next_id(),
        shapes: diagram
            .shapes()
            .map(|(id, shape)| ShapeEntry {
                id: nonzero_ordinal_of(id),
                shape: shape.into(),
            })
            .collect(),
    }
}

impl From<&DiagramShape> for ShapeInput {
    fn from(shape: &DiagramShape) -> Self {
        match shape {
            DiagramShape::Box {
                at,
                size,
                stroke,
                fill,
                text,
            } => Self::Box {
                at: PosDescription { x: at.x, y: at.y },
                size: SizeDescription {
                    width: size.width,
                    height: size.height,
                },
                stroke: stroke.0.clone(),
                fill: fill.clone(),
                text: text.clone(),
            },
            DiagramShape::Line {
                at,
                len,
                orientation,
                stroke,
            } => Self::Line {
                at: PosDescription { x: at.x, y: at.y },
                len: *len,
                orientation: (*orientation).into(),
                stroke: stroke.0.clone(),
            },
            DiagramShape::Connector { from, to, stroke } => Self::Connector {
                from: from.into(),
                to: to.into(),
                stroke: stroke.0.clone(),
            },
        }
    }
}

impl From<&DiagramEndpoint> for Endpoint {
    fn from(endpoint: &DiagramEndpoint) -> Self {
        let (at, leaving) = match endpoint.at {
            EndpointAt::Absolute { at, leaving } => {
                (At::Point { x: at.x, y: at.y }, Some(leaving.into()))
            }
            EndpointAt::Reference(reference) => (
                At::Reference {
                    shape: nonzero_ordinal_of(reference.id),
                    anchor: reference.anchor.into(),
                    offset: OffsetDescription {
                        dx: reference.offset.dx,
                        dy: reference.offset.dy,
                    },
                    out: reference.out,
                },
                None,
            ),
        };
        Self {
            at,
            leaving,
            terminal: (&endpoint.terminal).into(),
        }
    }
}

impl From<&CoreTerminal> for Terminal {
    fn from(terminal: &CoreTerminal) -> Self {
        match terminal {
            CoreTerminal::Glyph { glyph } => Self::Glyph {
                glyph: glyph.clone(),
            },
            CoreTerminal::Symbol { style } => Self::Symbol {
                style: style.0.clone(),
            },
            CoreTerminal::Arm => Self::Arm,
        }
    }
}

impl From<CoreOrientation> for Orientation {
    fn from(orientation: CoreOrientation) -> Self {
        match orientation {
            CoreOrientation::Horizontal => Self::Horizontal,
            CoreOrientation::Vertical => Self::Vertical,
        }
    }
}

impl From<Direction> for Leaving {
    fn from(leaving: Direction) -> Self {
        match leaving {
            Direction::Up => Self::Up,
            Direction::Right => Self::Right,
            Direction::Down => Self::Down,
            Direction::Left => Self::Left,
        }
    }
}

impl From<Anchor> for AnchorDescription {
    fn from(anchor: Anchor) -> Self {
        match anchor {
            Anchor::Top => Self::Top,
            Anchor::Right => Self::Right,
            Anchor::Bottom => Self::Bottom,
            Anchor::Left => Self::Left,
        }
    }
}

pub(super) fn serialize_glyph<S: Serializer>(
    glyph: &Glyph,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(glyph.as_str())
}

#[allow(clippy::ref_option)] // serde passes the field by reference
pub(super) fn serialize_fill<S: Serializer>(
    fill: &Option<Glyph>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    fill.as_ref().map(Glyph::as_str).serialize(serializer)
}

#[allow(clippy::ref_option)] // serde passes the field by reference
pub(super) fn serialize_text<S: Serializer>(
    text: &Option<Text>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    text.as_ref()
        .map(|text| {
            text.lines()
                .iter()
                .map(|line| line.iter().map(Glyph::as_str).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .serialize(serializer)
}
