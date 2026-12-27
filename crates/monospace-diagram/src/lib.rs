//! The model that holds a diagram after it is drawn: shapes in an order, drawable.
//!
//! See [`docs/diagram-model.md`](../../../docs/diagram-model.md) for the design this crate
//! implements.

mod delta;
mod diagram;
mod position;
mod shape;
mod utilities;

#[cfg(test)]
mod gallery;

pub use delta::Delta;
pub use diagram::Diagram;
pub use monospace_core::{Direction, Orientation, Pos, ShapeId, Size, Stroke, Terminal, Text};
pub use position::{Anchor, Position, Reference};
pub use shape::{
    End, Endpoint, EndpointAt, ResolvedAnchor, ResolvedEndpoint, Shape, ShapeGeometry,
};
