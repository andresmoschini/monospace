//! The WebAssembly bindings over the portable crates: a typed description object in, a
//! picture out, and a stateful session a browser editor can hold.
//!
//! `renderDescription(description, window)` is the stateless slice: it takes a drawing
//! that already exists as a plain object — the description format's envelope, shapes with
//! their ids, connector endpoints — and answers the text of those shapes drawn into the
//! caller's window, with each cell's owner beside it. No session, no state between
//! calls: the same object and window answer the same picture every time, and a refusal
//! on one call leaves the next call untouched because there is nothing to touch.
//!
//! `footprintDescription(description)` answers the same diagram's footprint without a
//! window: the smallest and largest coordinates the drawing stamps, or `null` when
//! nothing was stamped.
//!
//! `geometryDescription(description)` answers each figure's resolved geometry without
//! a window: bounds, anchors, and connector endpoints, with `null` for an unresolved
//! reference or a free point's anchor cell.
//!
//! `MonospaceSession` is the stateful one: `open` reads description text or an object
//! into `monospace_editing::Session`, `perform` and `add` change it, `preview`
//! simulates a command without changing it, `undo` and `redo` walk its history,
//! `serialize` writes description text, `describe` snapshots the diagram as an object,
//! `render` draws a window of it, `footprint` measures the diagram that stands now, and
//! `geometry` answers its resolved geometry. The Rust session is replaced inside the
//! object, so TypeScript sees a mutable session while the model still hands out no
//! `&mut Session` and no `&mut Diagram`.
//!
//! # Design notes
//!
//! **The object becomes a diagram through public calls, then draws once.** The boundary
//! deserializes private DTOs that mirror the description format's spelling (that crate's
//! own types are private by design), builds the diagram with
//! `Diagram::numbered_from(next_id)` and `add_under(id, shape)` in array order — so a
//! repeated `id` replaces its earlier figure in its place and a connector may name a
//! figure written after it, exactly as entries arriving as file text behave — draws it
//! into a fresh buffer over the caller's window with `monospace_glyph_sets::all()`, and
//! answers the buffer's text with each cell's owner read back from that same buffer.
//! The string the caller never wrote is never built: going through
//! `monospace_description::parse` would spend its errors on a format nobody spelled.
//!
//! **Refusals name the field, at this boundary.** The TypeScript facade refuses the
//! structural half at compile time; the values are refused here carrying the
//! deserialization message: a missing `next_id`, `shapes` or `id`, an unknown `kind` at
//! any level, a zero `next_id` or `id`, a number outside the range the model holds, a
//! `fill` that is not one grapheme cluster, text with a control character other than a
//! newline, and a window whose size is negative or not a whole number of cells.
//!
//! **No domain logic lives here.** Every rule the picture obeys belongs to the portable
//! crates; this crate only converts, calls and converts back. The hand-written
//! TypeScript facade (`index.d.ts` beside this manifest) declares the plain-object
//! surface, and the example beside it is typechecked against that facade.
//!
//! **The wire types are this crate's own serde DTOs.** The description's types are
//! private by design, and the editing layer has no serde and no vocabulary for text;
//! both vocabularies are spelled here at the boundary that needs them. A command arrives
//! tagged by `kind` with lower camel case fields, a shape to add arrives in the
//! description's own spelling minus the `id` the diagram assigns, and endpoints use the
//! `"from"` and `"to"` names the description format already writes.
//!
//! **A session snapshot uses the same DTOs in reverse.** Reading the model directly
//! avoids serializing and parsing text and keeps the snapshot independent of the session.
//! The DTO writer mirrors the file writer's omissions so that opening either spelling
//! restores the same diagram without recording steps.

mod snapshot;

use std::{fmt, num::NonZeroU16};

use monospace_core::{
    Buffer, Direction, Footprint, FootprintSink, Glyph, Offset, Orientation as CoreOrientation,
    OwnerReader, Pos, Stroke, SymbolStyleName, Text, Window,
};
use monospace_description::{parse as parse_description, serialize as serialize_description};
use monospace_diagram::{
    Anchor, Delta, Diagram, End, Endpoint as DiagramEndpoint, Reference, ResolvedAnchor,
    ResolvedEndpoint, Shape as DiagramShape, ShapeGeometry, ShapeId,
};
use monospace_editing::{
    Affected, Command as EditingCommand, PerformOutcome, PreviewOutcome, Session,
};
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};
use wasm_bindgen::prelude::*;

use snapshot::{describe_session, serialize_fill, serialize_glyph, serialize_text};

/// Serde's scalar range and type errors don't carry the key they were read under.
/// Attach it at the field, so the caller can find the value without guessing its type.
macro_rules! named_fields {
    ($($name:ident : $value:ty),+ $(,)?) => {$(
        fn $name<'de, D>(deserializer: D) -> Result<$value, D::Error>
        where
            D: Deserializer<'de>,
        {
            <$value>::deserialize(deserializer).map_err(|error| {
                serde::de::Error::custom(format!("`{}`: {error}", stringify!($name)))
            })
        }
    )+};
}

named_fields! {
    x: i16, y: i16, dx: i16, dy: i16, out: i16,
    width: u16, height: u16, len: u16,
    orientation: Orientation, anchor: AnchorDescription, leaving: Option<Leaving>,
    stroke: String, style: String,
}

/// The ordinal the three identity fields share, refused by the field's own name.
///
/// An identity is a number greater than zero, deserialized so a zero or a string is
/// refused naming the field it arrived in rather than as serde's bare range error —
/// the same wording the file reader uses, because the mistake is the same mistake.
fn ordinal<'de, D>(field: &'static str, deserializer: D) -> Result<NonZeroU16, D::Error>
where
    D: Deserializer<'de>,
{
    NonZeroU16::deserialize(deserializer)
        .map_err(|error| serde::de::Error::custom(format!("`{field}` is an ordinal: {error}")))
}

/// The `id` of an entry in `shapes`.
fn id<'de, D>(deserializer: D) -> Result<NonZeroU16, D::Error>
where
    D: Deserializer<'de>,
{
    ordinal("id", deserializer)
}

/// The `next_id` a diagram's numbering resumes from.
fn next_id<'de, D>(deserializer: D) -> Result<NonZeroU16, D::Error>
where
    D: Deserializer<'de>,
{
    ordinal("next_id", deserializer)
}

/// The `shape` a reference names.
fn shape<'de, D>(deserializer: D) -> Result<NonZeroU16, D::Error>
where
    D: Deserializer<'de>,
{
    ordinal("shape", deserializer)
}

/// The `target` a `hang` command names.
fn target<'de, D>(deserializer: D) -> Result<NonZeroU16, D::Error>
where
    D: Deserializer<'de>,
{
    ordinal("target", deserializer)
}

/// Deserializes a required glyph field: exactly one grapheme cluster, no control
/// character — the same refusal the file reader reports for a bad `fill`.
fn deserialize_glyph<'de, D>(deserializer: D) -> Result<Glyph, D::Error>
where
    D: Deserializer<'de>,
{
    read_glyph("glyph", deserializer)
}

fn read_glyph<'de, D>(field: &str, deserializer: D) -> Result<Glyph, D::Error>
where
    D: Deserializer<'de>,
{
    let text = String::deserialize(deserializer)
        .map_err(|error| serde::de::Error::custom(format!("`{field}`: {error}")))?;
    validate_glyph(field, &text)
}

fn validate_glyph<E: serde::de::Error>(field: &str, text: &str) -> Result<Glyph, E> {
    Glyph::new(text).ok_or_else(|| {
        E::custom(format!(
            "`{field}`: {text:?} is not exactly one grapheme cluster"
        ))
    })
}

/// Deserializes an optional glyph field (`fill`): absent stays `None`; present, it is
/// checked the same way a required one is.
fn deserialize_optional_glyph<'de, D>(deserializer: D) -> Result<Option<Glyph>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)
        .map_err(|error| serde::de::Error::custom(format!("`fill`: {error}")))?;
    value
        .as_deref()
        .map(|text| validate_glyph("fill", text))
        .transpose()
}

/// Deserializes a text field: one string split on newlines, any other control
/// character refused by the field's name.
fn deserialize_text<'de, D>(deserializer: D) -> Result<Text, D::Error>
where
    D: Deserializer<'de>,
{
    let content = String::deserialize(deserializer)
        .map_err(|error| serde::de::Error::custom(format!("`text`: {error}")))?;
    Text::new(&content).ok_or_else(|| {
        serde::de::Error::custom(format!(
            "`text` is lines of glyphs: {content:?} holds a control character that is not a \
             newline"
        ))
    })
}

/// Deserializes an optional text field (`text`): absent stays `None`; present, it is
/// checked the same way a required one is.
fn deserialize_optional_text<'de, D>(deserializer: D) -> Result<Option<Text>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    struct Wrapper(#[serde(deserialize_with = "deserialize_text")] Text);

    Ok(Option::<Wrapper>::deserialize(deserializer)?.map(|wrapper| wrapper.0))
}

/// Whether a line runs along a row or a column.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Orientation {
    Horizontal,
    Vertical,
}

impl From<Orientation> for CoreOrientation {
    fn from(orientation: Orientation) -> Self {
        match orientation {
            Orientation::Horizontal => CoreOrientation::Horizontal,
            Orientation::Vertical => CoreOrientation::Vertical,
        }
    }
}

/// The direction a connector endpoint leaves in.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Leaving {
    Up,
    Right,
    Down,
    Left,
}

impl From<Leaving> for Direction {
    fn from(leaving: Leaving) -> Self {
        match leaving {
            Leaving::Up => Direction::Up,
            Leaving::Right => Direction::Right,
            Leaving::Down => Direction::Down,
            Leaving::Left => Direction::Left,
        }
    }
}

/// Which of a figure's four sides an endpoint hangs from.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum AnchorDescription {
    Top,
    Right,
    Bottom,
    Left,
}

impl From<AnchorDescription> for Anchor {
    fn from(anchor: AnchorDescription) -> Self {
        match anchor {
            AnchorDescription::Top => Anchor::Top,
            AnchorDescription::Right => Anchor::Right,
            AnchorDescription::Bottom => Anchor::Bottom,
            AnchorDescription::Left => Anchor::Left,
        }
    }
}

/// What an endpoint's `terminal` is, tagged by `kind`: one chosen glyph, one symbol in
/// a named style, or one arm. An unrecognized `kind` is reported by name.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Terminal {
    Glyph {
        #[serde(
            deserialize_with = "deserialize_glyph",
            serialize_with = "serialize_glyph"
        )]
        glyph: Glyph,
    },
    Symbol {
        #[serde(deserialize_with = "style")]
        style: String,
    },
    Arm,
}

impl From<Terminal> for monospace_core::Terminal {
    fn from(terminal: Terminal) -> Self {
        match terminal {
            Terminal::Glyph { glyph } => monospace_core::Terminal::Glyph { glyph },
            Terminal::Symbol { style } => monospace_core::Terminal::Symbol {
                style: SymbolStyleName::from(style.as_str()),
            },
            Terminal::Arm => monospace_core::Terminal::Arm,
        }
    }
}

/// How far from that side an endpoint stands. Absent is zero, so a reference standing
/// on the side itself spells three fields rather than five.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
struct OffsetDescription {
    #[serde(deserialize_with = "dx")]
    dx: i16,
    #[serde(deserialize_with = "dy")]
    dy: i16,
}

impl From<OffsetDescription> for Delta {
    fn from(offset: OffsetDescription) -> Self {
        Delta {
            dx: offset.dx,
            dy: offset.dy,
        }
    }
}

/// A command's `by` has named axes. The derived struct deserializer also accepts
/// sequences, so only forward maps to it without changing description offsets.
fn command_displacement<'de, D>(deserializer: D) -> Result<OffsetDescription, D::Error>
where
    D: Deserializer<'de>,
{
    struct DisplacementVisitor;

    impl<'de> Visitor<'de> for DisplacementVisitor {
        type Value = OffsetDescription;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a `{ dx, dy }` object for `by`")
        }

        fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
            OffsetDescription::deserialize(MapAccessDeserializer::new(map))
        }
    }

    deserializer.deserialize_any(DisplacementVisitor)
}

/// An import's `diagram` must be a plain description object, not text or a
/// sequence. The derived struct deserializer also accepts sequences, so only
/// forward maps to it.
fn import_diagram<'de, D>(deserializer: D) -> Result<Description, D::Error>
where
    D: Deserializer<'de>,
{
    struct ImportDiagramVisitor;

    impl<'de> Visitor<'de> for ImportDiagramVisitor {
        type Value = Description;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a plain description object for `diagram`")
        }

        fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
            Description::deserialize(MapAccessDeserializer::new(map))
        }
    }

    deserializer.deserialize_any(ImportDiagramVisitor)
}

/// What an endpoint's `at` is, tagged by `kind`: a point, or a reference to a side of
/// another figure. The tag is the rule: a file cannot say both, cannot say neither,
/// and cannot say one by mistake.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum At {
    Point {
        #[serde(deserialize_with = "x")]
        x: i16,
        #[serde(deserialize_with = "y")]
        y: i16,
    },
    Reference {
        #[serde(deserialize_with = "shape")]
        shape: NonZeroU16,
        #[serde(deserialize_with = "anchor")]
        anchor: AnchorDescription,
        #[serde(default)]
        offset: OffsetDescription,
        #[serde(default, deserialize_with = "out", skip_serializing_if = "is_zero")]
        out: i16,
    },
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes the field by reference
fn is_zero(value: &i16) -> bool {
    *value == 0
}

/// One endpoint of a connector: where it stands, the direction it leaves in, and its
/// terminal.
///
/// A point endpoint requires `leaving`; a reference endpoint derives its leaving
/// direction from its anchor and must not specify one. Both mistakes are refused
/// naming `leaving` rather than read as either.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
struct Endpoint {
    at: At,
    #[serde(skip_serializing_if = "Option::is_none")]
    leaving: Option<Leaving>,
    terminal: Terminal,
}

impl<'de> Deserialize<'de> for Endpoint {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct RawEndpoint {
            at: At,
            #[serde(default, deserialize_with = "leaving")]
            leaving: Option<Leaving>,
            terminal: Terminal,
        }

        let raw = RawEndpoint::deserialize(deserializer)?;
        match (&raw.at, raw.leaving) {
            (At::Point { .. }, None) => Err(serde::de::Error::missing_field("leaving")),
            (At::Reference { .. }, Some(_)) => Err(serde::de::Error::custom(
                "a reference endpoint derives its leaving direction from its anchor and must \
                 not specify `leaving`",
            )),
            _ => Ok(Self {
                at: raw.at,
                leaving: raw.leaving,
                terminal: raw.terminal,
            }),
        }
    }
}

impl From<Endpoint> for DiagramEndpoint {
    fn from(endpoint: Endpoint) -> Self {
        match endpoint.at {
            At::Point { x, y } => DiagramEndpoint::absolute(
                Pos { x, y },
                endpoint
                    .leaving
                    .expect("a deserialized point endpoint always has a leaving direction")
                    .into(),
                endpoint.terminal.into(),
            ),
            At::Reference {
                shape,
                anchor,
                offset,
                out,
            } => DiagramEndpoint::reference(
                Reference::new(ShapeId::new(shape), anchor.into(), offset.into(), out),
                endpoint.terminal.into(),
            ),
        }
    }
}

/// One figure's drawing parameters, tagged by `kind`: the description's three shape
/// kinds without the `id` the diagram assigns.
///
/// **The command that adds a figure and the render slice share this type**, so there is
/// one spelling of a box at this boundary rather than two that can drift. [`ShapeEntry`]
/// puts the identity back beside it for a description, where every figure carries one.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum ShapeInput {
    Box {
        at: PosDescription,
        size: SizeDescription,
        #[serde(deserialize_with = "stroke")]
        stroke: String,
        #[serde(
            default,
            deserialize_with = "deserialize_optional_glyph",
            serialize_with = "serialize_fill",
            skip_serializing_if = "Option::is_none"
        )]
        fill: Option<Glyph>,
        #[serde(
            default,
            deserialize_with = "deserialize_optional_text",
            serialize_with = "serialize_text",
            skip_serializing_if = "Option::is_none"
        )]
        text: Option<Text>,
    },
    Line {
        at: PosDescription,
        #[serde(deserialize_with = "len")]
        len: u16,
        #[serde(deserialize_with = "orientation")]
        orientation: Orientation,
        #[serde(deserialize_with = "stroke")]
        stroke: String,
    },
    Connector {
        from: Endpoint,
        to: Endpoint,
        #[serde(deserialize_with = "stroke")]
        stroke: String,
    },
}

impl From<ShapeInput> for DiagramShape {
    fn from(input: ShapeInput) -> Self {
        match input {
            ShapeInput::Box {
                at,
                size,
                stroke,
                fill,
                text,
            } => DiagramShape::Box {
                at: at.into(),
                size: size.into(),
                stroke: stroke.as_str().into(),
                fill,
                text,
            },
            ShapeInput::Line {
                at,
                len,
                orientation,
                stroke,
            } => DiagramShape::Line {
                at: at.into(),
                len,
                orientation: orientation.into(),
                stroke: stroke.as_str().into(),
            },
            ShapeInput::Connector {
                from, to, stroke, ..
            } => DiagramShape::Connector {
                from: from.into(),
                to: to.into(),
                stroke: stroke.as_str().into(),
            },
        }
    }
}

/// One entry in a description's `shapes` array: a [`ShapeInput`] under the `id` it is
/// held by, required so leaving the identity out is refused by name.
#[derive(Deserialize, Serialize, Debug, PartialEq, Eq)]
struct ShapeEntry {
    #[serde(deserialize_with = "id")]
    id: NonZeroU16,
    #[serde(flatten)]
    shape: ShapeInput,
}

impl ShapeEntry {
    /// The identity this entry's shape is held under, read before the shape converts:
    /// the figure carries no identity, the diagram holds the one written here.
    fn id(&self) -> ShapeId {
        ShapeId::new(self.id)
    }
}

/// Which endpoint of a connector a command targets, spelled as the description format
/// spells the two endpoint keys.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum EndTarget {
    From,
    To,
}

impl From<EndTarget> for End {
    fn from(end: EndTarget) -> Self {
        match end {
            EndTarget::From => Self::From,
            EndTarget::To => Self::To,
        }
    }
}

/// One thing a caller means to do, tagged by `kind`.
///
/// One arm per variant of [`EditingCommand`], with the variant's fields in lower camel
/// case: ids are numbers, displacements are `{ dx, dy }` because [`Delta`] names its
/// axes that way, a connector endpoint is `"from"` or `"to"`, and a figure to add is a
/// [`ShapeInput`] without an identity. The mapping below is the whole of this type's
/// work, and each arm is pinned by a native test.
#[derive(Deserialize, Debug)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum CommandInput {
    Move {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
        #[serde(deserialize_with = "command_displacement")]
        by: OffsetDescription,
    },
    Resize {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
        #[serde(deserialize_with = "command_displacement")]
        by: OffsetDescription,
    },
    RotateLine {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
    },
    SetStroke {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
        stroke: String,
    },
    SetText {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
        #[serde(default, deserialize_with = "deserialize_optional_text")]
        text: Option<Text>,
    },
    InvertTerminals {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
    },
    MoveEndpoint {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
        end: EndTarget,
        #[serde(deserialize_with = "command_displacement")]
        by: OffsetDescription,
        out: i16,
    },
    ResetEndpoint {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
        end: EndTarget,
    },
    SetEndpointTerminal {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
        end: EndTarget,
        terminal: Terminal,
    },
    DetachEndpoint {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
        end: EndTarget,
    },
    SetEndpointLeaving {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
        end: EndTarget,
        leaving: Leaving,
    },
    Hang {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
        end: EndTarget,
        #[serde(deserialize_with = "target")]
        target: NonZeroU16,
        anchor: AnchorDescription,
    },
    Forward {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
    },
    Backward {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
    },
    ToFront {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
    },
    ToBack {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
    },
    Add {
        shape: ShapeInput,
    },
    Remove {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
    },
    Clear,
    Import {
        #[serde(deserialize_with = "import_diagram")]
        diagram: Description,
    },
    SetEndpointPoint {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
        end: EndTarget,
        at: PosDescription,
        #[serde(default, deserialize_with = "leaving")]
        leaving: Option<Leaving>,
    },
    Batch {
        commands: Vec<CommandInput>,
    },
}

impl From<CommandInput> for EditingCommand {
    fn from(input: CommandInput) -> Self {
        match input {
            CommandInput::Move { id, by } => Self::Move {
                id: ShapeId::new(id),
                by: by.into(),
            },
            CommandInput::Resize { id, by } => Self::Resize {
                id: ShapeId::new(id),
                by: by.into(),
            },
            CommandInput::RotateLine { id } => Self::RotateLine {
                id: ShapeId::new(id),
            },
            CommandInput::SetStroke { id, stroke } => Self::SetStroke {
                id: ShapeId::new(id),
                stroke: Stroke::from(stroke.as_str()),
            },
            CommandInput::SetText { id, text } => Self::SetText {
                id: ShapeId::new(id),
                text,
            },
            CommandInput::InvertTerminals { id } => Self::InvertTerminals {
                id: ShapeId::new(id),
            },
            CommandInput::MoveEndpoint { id, end, by, out } => Self::MoveEndpoint {
                id: ShapeId::new(id),
                end: end.into(),
                by: by.into(),
                out,
            },
            CommandInput::ResetEndpoint { id, end } => Self::ResetEndpoint {
                id: ShapeId::new(id),
                end: end.into(),
            },
            CommandInput::SetEndpointTerminal { id, end, terminal } => Self::SetEndpointTerminal {
                id: ShapeId::new(id),
                end: end.into(),
                terminal: terminal.into(),
            },
            CommandInput::DetachEndpoint { id, end } => Self::DetachEndpoint {
                id: ShapeId::new(id),
                end: end.into(),
            },
            CommandInput::SetEndpointLeaving { id, end, leaving } => Self::SetEndpointLeaving {
                id: ShapeId::new(id),
                end: end.into(),
                leaving: leaving.into(),
            },
            CommandInput::Hang {
                id,
                end,
                target,
                anchor,
            } => Self::Hang {
                id: ShapeId::new(id),
                end: end.into(),
                target: ShapeId::new(target),
                anchor: anchor.into(),
            },
            CommandInput::Forward { id } => Self::Forward {
                id: ShapeId::new(id),
            },
            CommandInput::Backward { id } => Self::Backward {
                id: ShapeId::new(id),
            },
            CommandInput::ToFront { id } => Self::ToFront {
                id: ShapeId::new(id),
            },
            CommandInput::ToBack { id } => Self::ToBack {
                id: ShapeId::new(id),
            },
            CommandInput::Add { shape } => Self::Add {
                shape: shape.into(),
            },
            CommandInput::Remove { id } => Self::Remove {
                id: ShapeId::new(id),
            },
            CommandInput::Clear => Self::Clear,
            CommandInput::Import { diagram } => Self::Import {
                diagram: diagram.into(),
            },
            CommandInput::SetEndpointPoint {
                id,
                end,
                at,
                leaving,
            } => Self::SetEndpointPoint {
                id: ShapeId::new(id),
                end: end.into(),
                at: at.into(),
                leaving: leaving.map(Into::into),
            },
            CommandInput::Batch { commands } => Self::Batch {
                commands: commands.into_iter().map(Self::from).collect(),
            },
        }
    }
}

/// A position, mirroring the core's ranges so an out-of-range number is refused the
/// way the file format refuses it.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
struct PosDescription {
    #[serde(deserialize_with = "x")]
    x: i16,
    #[serde(deserialize_with = "y")]
    y: i16,
}

impl From<PosDescription> for Pos {
    fn from(pos: PosDescription) -> Self {
        Pos { x: pos.x, y: pos.y }
    }
}

impl From<Pos> for PosDescription {
    fn from(pos: Pos) -> Self {
        Self { x: pos.x, y: pos.y }
    }
}

/// A diagram's footprint at this boundary: the smallest and largest coordinates
/// stamped, mirroring the core's `Footprint` spelling as two positions.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
struct FootprintDescription {
    min: PosDescription,
    max: PosDescription,
}

impl From<Footprint> for FootprintDescription {
    fn from(footprint: Footprint) -> Self {
        Self {
            min: footprint.min.into(),
            max: footprint.max.into(),
        }
    }
}

/// A size, mirroring the core's ranges.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
struct SizeDescription {
    #[serde(deserialize_with = "width")]
    width: u16,
    #[serde(deserialize_with = "height")]
    height: u16,
}

impl From<SizeDescription> for monospace_core::Size {
    fn from(size: SizeDescription) -> Self {
        monospace_core::Size {
            width: size.width,
            height: size.height,
        }
    }
}

/// The whole of one description object: the ordinal the next shape takes, and the
/// figures in drawing order. Both fields are required, so leaving either out is
/// refused by name.
#[derive(Deserialize, Serialize, Debug, PartialEq, Eq)]
struct Description {
    #[serde(deserialize_with = "next_id")]
    next_id: NonZeroU16,
    #[serde(deserialize_with = "description_shapes")]
    shapes: Vec<ShapeEntry>,
}

/// Serde names unrecognized tagged variants but not their discriminant key. In a
/// description the only unlabelled variants are the three `kind` tags; the other
/// enums are deserialized under their own field names.
fn description_shapes<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<ShapeEntry>, D::Error> {
    Vec::deserialize(deserializer).map_err(|error| {
        let message = error.to_string();
        if message.starts_with("unknown variant ")
            || message.contains("expected variant identifier")
        {
            serde::de::Error::custom(format!("`shapes` (`kind`): {message}"))
        } else {
            serde::de::Error::custom(format!("`shapes`: {message}"))
        }
    })
}

impl From<Description> for Diagram {
    fn from(description: Description) -> Self {
        description.shapes.into_iter().fold(
            Self::numbered_from(description.next_id),
            |diagram, entry| diagram.add_under(entry.id(), entry.shape.into()),
        )
    }
}

/// The caller's window as it arrives: four numbers, unchecked until they are read.
///
/// The fields arrive as floating point so a non-integer or out-of-range size is
/// refused naming the field it was written in, which deserializing straight into the
/// core's integer types cannot do: serde's range error names the expected type, never
/// the key.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
struct WindowRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl WindowRect {
    /// The window these numbers name, or the refusal naming the field that is wrong.
    fn window(self) -> Result<Window, String> {
        Ok(Window {
            origin: Pos {
                x: coordinate("x", self.x)?,
                y: coordinate("y", self.y)?,
            },
            size: monospace_core::Size {
                width: size("width", self.width)?,
                height: size("height", self.height)?,
            },
        })
    }
}

/// One window coordinate: a whole cell position inside the range the model holds.
fn coordinate(field: &str, value: f64) -> Result<i16, String> {
    whole(field, value).and_then(|value| {
        i16::try_from(value)
            .map_err(|_| format!("`{field}` is outside the range the model holds: {value}"))
    })
}

/// One window size: a whole number of cells, never negative, inside the range the
/// model holds. Zero is a size with no positions and is allowed.
fn size(field: &str, value: f64) -> Result<u16, String> {
    whole(field, value).and_then(|value| {
        u16::try_from(value).map_err(|_| {
            if value < 0 {
                format!("`{field}` is a size and is never negative: {value}")
            } else {
                format!("`{field}` is outside the range the model holds: {value}")
            }
        })
    })
}

/// A window number read as a whole cell count, or the refusal naming its field.
fn whole(field: &str, value: f64) -> Result<i64, String> {
    // The bound is 2^53, under which every whole `f64` is an exact integer, so the
    // cast below truncates nothing: the fractional case never reaches it.
    #[allow(clippy::cast_possible_truncation)]
    let whole = value.is_finite() && value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0;
    if whole {
        #[allow(clippy::cast_possible_truncation)]
        Ok(value as i64)
    } else {
        Err(format!("`{field}` is a whole number of cells: {value}"))
    }
}

/// The picture one call answers: the text, and who decided each of its cells.
#[derive(serde::Serialize, Debug, Clone, PartialEq, Eq)]
struct RenderedPicture {
    text: String,
    owners: Vec<Vec<Option<u16>>>,
}

/// The rectangle a figure reaches: origin plus size, the same shape the model holds.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
struct BoundsOutput {
    x: i16,
    y: i16,
    width: u16,
    height: u16,
}

/// One of a figure's four sides resolved to the cell it stands on and the direction a
/// connector leaves it in.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
struct ResolvedAnchorOutput {
    anchor: AnchorDescription,
    cell: PosDescription,
    leaving: Leaving,
}

impl From<ResolvedAnchor> for ResolvedAnchorOutput {
    fn from(resolved: ResolvedAnchor) -> Self {
        Self {
            anchor: resolved.anchor.into(),
            cell: resolved.cell.into(),
            leaving: resolved.leaving.into(),
        }
    }
}

/// One connector endpoint resolved to the cells a client overlays: where its terminal
/// stands, the base anchor cell (absent for a free point, spelled `null`), and the
/// direction it leaves in.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ResolvedEndpointOutput {
    terminal_cell: PosDescription,
    anchor_cell: Option<PosDescription>,
    leaving: Leaving,
}

impl From<ResolvedEndpoint> for ResolvedEndpointOutput {
    fn from(resolved: ResolvedEndpoint) -> Self {
        Self {
            terminal_cell: resolved.terminal_cell.into(),
            anchor_cell: resolved.anchor_cell.map(Into::into),
            leaving: resolved.leaving.into(),
        }
    }
}

/// One figure's resolved geometry, tagged by `kind`: a box or a line carries its bounds
/// and its four cardinal anchors in `[top, right, bottom, left]` order, a connector
/// carries both endpoints with `null` for a reference that does not resolve.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum ShapeGeometryOutput {
    Box {
        id: u16,
        bounds: BoundsOutput,
        anchors: [ResolvedAnchorOutput; 4],
    },
    Line {
        id: u16,
        bounds: BoundsOutput,
        orientation: Orientation,
        anchors: [ResolvedAnchorOutput; 4],
    },
    Connector {
        id: u16,
        from: Option<ResolvedEndpointOutput>,
        to: Option<ResolvedEndpointOutput>,
    },
}

impl From<ShapeGeometry> for ShapeGeometryOutput {
    fn from(geometry: ShapeGeometry) -> Self {
        match geometry {
            ShapeGeometry::Box {
                id,
                at,
                size,
                anchors,
            } => Self::Box {
                id: ordinal_of(id),
                bounds: bounds_of(at, size),
                anchors: anchors.map(Into::into),
            },
            ShapeGeometry::Line {
                id,
                at,
                size,
                orientation,
                anchors,
            } => Self::Line {
                id: ordinal_of(id),
                bounds: bounds_of(at, size),
                orientation: orientation.into(),
                anchors: anchors.map(Into::into),
            },
            ShapeGeometry::Connector { id, from, to } => Self::Connector {
                id: ordinal_of(id),
                from: from.map(Into::into),
                to: to.map(Into::into),
            },
        }
    }
}

fn bounds_of(at: Pos, size: monospace_core::Size) -> BoundsOutput {
    BoundsOutput {
        x: at.x,
        y: at.y,
        width: size.width,
        height: size.height,
    }
}

/// The resolved geometry of every figure in `diagram`, in drawing order.
fn geometry_of(diagram: &Diagram) -> Vec<ShapeGeometryOutput> {
    diagram.geometry().into_iter().map(Into::into).collect()
}

/// The resolved geometry of the diagram a description object holds.
fn geometry_description(description: Description) -> Vec<ShapeGeometryOutput> {
    geometry_of(&description.into())
}

/// The scope a recorded step touched: a figure id, or `"whole"` for a whole-diagram
/// step. The same spelling `undo` and `redo` answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AffectedOutput {
    One(u16),
    Whole,
}

impl From<Affected> for AffectedOutput {
    fn from(affected: Affected) -> Self {
        match affected {
            Affected::One(id) => Self::One(ordinal_of(id)),
            Affected::Whole => Self::Whole,
        }
    }
}

impl Serialize for AffectedOutput {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::One(id) => serializer.serialize_u16(*id),
            Self::Whole => serializer.serialize_str("whole"),
        }
    }
}

/// The answer of `perform`: the command applied and the scope it touched, it changed
/// nothing, or it is invalid against the current diagram with the reason why.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum PerformResultOutput {
    Applied { affected: AffectedOutput },
    Noop,
    Invalid { reason: String },
}

/// The answer of `preview`: the same three outcomes as `perform`, with the picture of
/// the window and the resolved geometry of the diagram the command would leave.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum PreviewResultOutput {
    Applied {
        affected: AffectedOutput,
        picture: RenderedPicture,
        geometry: Vec<ShapeGeometryOutput>,
    },
    Noop,
    Invalid {
        reason: String,
    },
}

/// The ordinal an identity writes, read back out of its `Display` — the only door the
/// core leaves open, and the one the file reader uses for the same answer.
fn ordinal_of(id: ShapeId) -> u16 {
    nonzero_ordinal_of(id).get()
}

fn nonzero_ordinal_of(id: ShapeId) -> NonZeroU16 {
    id.to_string()
        .parse::<NonZeroU16>()
        .expect("ShapeId displays its NonZeroU16")
}

/// Measures `diagram` into an empty window through a `FootprintSink`, answering
/// the bounds of the stamps themselves rather than of any picture.
///
/// The window is `0x0` at `(0, 0)` so no cell survives it: what the sink measures
/// is the traffic, which is what makes the answer independent of any window.
fn footprint_diagram(diagram: &Diagram) -> Option<FootprintDescription> {
    let mut buffer = Buffer::new(Window {
        origin: Pos { x: 0, y: 0 },
        size: monospace_core::Size {
            width: 0,
            height: 0,
        },
    });
    let mut sink = FootprintSink::new(&mut buffer);
    diagram.draw(&mut sink);
    sink.footprint().map(Into::into)
}

/// Measures the diagram a session holds now, answering its footprint or `None`
/// when nothing was stamped.
fn footprint_session(session: &Session) -> Option<FootprintDescription> {
    footprint_diagram(session.diagram())
}

/// Measures the diagram a description object holds, answering its footprint or
/// `None` when nothing was stamped. Infallible once the `Description` is read.
fn footprint_description(description: Description) -> Option<FootprintDescription> {
    footprint_diagram(&description.into())
}

/// Builds the diagram the object holds and draws it into the caller's window,
/// answering the buffer's text with each cell's owner read back from that same
/// buffer, front-most first because the buffer records who decided.
///
/// `owners` is exactly `height` rows of `width` entries, aligned with the text by
/// construction: both are read over the one window the drawing was made into.
fn render_description(
    description: Description,
    window: WindowRect,
) -> Result<RenderedPicture, String> {
    let window = window.window()?;
    Ok(render_diagram(&description.into(), window))
}

/// Draws `diagram` into the caller's window and answers the buffer's text with each
/// cell's owner read back from that same buffer, front-most first because the buffer
/// records who decided.
///
/// `owners` is exactly `height` rows of `width` entries, aligned with the text by
/// construction: both are read over the one window the drawing was made into.
fn render_diagram(diagram: &Diagram, window: Window) -> RenderedPicture {
    let mut buffer = Buffer::new(window);
    diagram.draw(&mut buffer);
    let text = monospace_core::render(&buffer, &monospace_glyph_sets::all(), buffer.window());

    let mut owners = Vec::with_capacity(usize::from(window.size.height));
    for row in 0..window.size.height {
        let mut cells = Vec::with_capacity(usize::from(window.size.width));
        for column in 0..window.size.width {
            let owner = window
                .position(Offset { x: column, y: row })
                .and_then(|at| buffer.owner(at))
                .map(ordinal_of);
            cells.push(owner);
        }
        owners.push(cells);
    }

    RenderedPicture { text, owners }
}

/// Answers the footprint of a typed description object: the smallest and largest
/// coordinates the drawing stamps, or `null` when nothing was stamped.
///
/// Stateless: the same description answers the same footprint every time, and a
/// refusal here throws carrying the deserialization message that names the field,
/// exactly as `renderDescription` refuses the same malformed description.
///
/// # Errors
///
/// Throws when the description is malformed: a missing `next_id`, `shapes` or
/// `id`, an unknown `kind`, a zero identity, a number outside its range, a `fill`
/// that is not one grapheme cluster, or text holding a control character other
/// than a newline.
#[wasm_bindgen(js_name = footprintDescription)]
pub fn footprint_description_js(description: JsValue) -> Result<JsValue, JsValue> {
    let description: Description =
        serde_wasm_bindgen::from_value(description).map_err(|error| thrown(&error.to_string()))?;
    to_js(&footprint_description(description))
}

/// Answers the resolved geometry of every figure in a typed description object, in
/// drawing order, or of a session by [`MonospaceSession::geometry`].
///
/// # Errors
///
/// Throws when the description is malformed, naming the field, exactly as
/// `renderDescription` refuses the same malformed description.
#[wasm_bindgen(js_name = geometryDescription)]
pub fn geometry_description_js(description: JsValue) -> Result<JsValue, JsValue> {
    let description: Description =
        serde_wasm_bindgen::from_value(description).map_err(|error| thrown(&error.to_string()))?;
    to_js(&geometry_description(description))
}

/// Renders a typed description object into the caller's window, answering the text
/// and who decided each cell.
///
/// Stateless: nothing is remembered between calls, so a refusal here throws carrying
/// the deserialization message that names the field, and the next call starts clean
/// by construction.
///
/// # Errors
///
/// Throws when either argument is malformed: a missing `next_id`, `shapes` or `id`,
/// an unknown `kind`, a zero identity, a number outside its range, a `fill` that is
/// not one grapheme cluster, text holding a control character other than a newline,
/// or a window with a negative or non-integer size.
#[wasm_bindgen(js_name = renderDescription)]
pub fn render_description_js(description: JsValue, window: JsValue) -> Result<JsValue, JsValue> {
    let description: Description =
        serde_wasm_bindgen::from_value(description).map_err(|error| thrown(&error.to_string()))?;
    let window: WindowRect =
        serde_wasm_bindgen::from_value(window).map_err(|error| thrown(&error.to_string()))?;
    let picture = render_description(description, window).map_err(|message| thrown(&message))?;
    to_js(&picture)
}

/// A stateful editing session over one diagram, held for as long as the caller keeps
/// the object.
///
/// The Rust [`Session`] is a value: every method hands a new one back. This object is
/// what makes that invisible from TypeScript — each mutating call keeps the value it
/// was given — without handing out a `&mut Session` or a `&mut Diagram`, which
/// [`docs/editing-model.md`](../../../docs/editing-model.md) §4 refuses. `open` reads
/// description text or a plain object. `serialize` writes description text,
/// `describe` takes an object snapshot, `render` draws the diagram that stands now,
/// and `footprint` measures it.
#[wasm_bindgen]
pub struct MonospaceSession {
    session: Session,
}

#[wasm_bindgen]
impl MonospaceSession {
    /// Opens description text or a plain description object with no history behind it.
    ///
    /// The text is what `monospace_description::parse` reads, which is the same text
    /// `serialize` writes. The object is the shape `describe` answers. An empty
    /// diagram is `{"next_id": 1, "shapes": []}` in either form.
    ///
    /// # Errors
    ///
    /// Throws on an invalid input type or malformed description, preserving the
    /// file parser's errors for text and naming the malformed field for an object.
    #[wasm_bindgen(js_name = open)]
    pub fn open(input: JsValue) -> Result<MonospaceSession, JsValue> {
        let session = if let Some(json) = input.as_string() {
            open_description(&json).map_err(|message| thrown(&message))?
        } else {
            if !is_plain_object(&input)? {
                return Err(thrown(
                    "expected description text or a plain description object",
                ));
            }
            let description = serde_wasm_bindgen::from_value(input)
                .map_err(|error| thrown(&error.to_string()))?;
            open_object_description(description)
        };
        Ok(Self { session })
    }

    /// Carries `command` out and answers its outcome: `{ kind: "applied", affected }`
    /// when the diagram changed and recorded one step, `{ kind: "noop" }` when the
    /// command is applicable but changes nothing, or `{ kind: "invalid", reason }` when
    /// it violates a precondition of the current diagram. `affected` is the id of the
    /// figure the step touched, or `"whole"` for a whole-diagram step.
    ///
    /// # Errors
    ///
    /// Throws when the command is malformed — carrying the deserialization message — or
    /// when a batch nests deeper than the wire limit, and leaves the session and its
    /// history exactly as they were.
    pub fn perform(&mut self, command: JsValue) -> Result<JsValue, JsValue> {
        check_wire_command_at(&command, 1)?;
        let command: CommandInput =
            serde_wasm_bindgen::from_value(command).map_err(|error| thrown(&error.to_string()))?;
        let (next, result) = perform_result(self.session.try_perform(command.into()));
        if let Some(session) = next {
            self.session = session;
        }
        to_js(&result)
    }

    /// Simulates `command` against the diagram that stands now without changing the
    /// session or its history, answering the same three outcomes as `perform`; on
    /// `applied` the answer also carries the picture of `window` and the resolved
    /// geometry of the diagram the command would leave.
    ///
    /// # Errors
    ///
    /// Throws when the command or the window is malformed — carrying the message that
    /// names what is wrong — or when a batch nests deeper than the wire limit.
    pub fn preview(&self, command: JsValue, window: JsValue) -> Result<JsValue, JsValue> {
        check_wire_command_at(&command, 1)?;
        let command: CommandInput =
            serde_wasm_bindgen::from_value(command).map_err(|error| thrown(&error.to_string()))?;
        let window: WindowRect =
            serde_wasm_bindgen::from_value(window).map_err(|error| thrown(&error.to_string()))?;
        let window = window.window().map_err(|message| thrown(&message))?;
        let result = preview_result(self.session.preview(&command.into()), window);
        to_js(&result)
    }

    /// The resolved geometry of every figure in the diagram that stands now, in
    /// drawing order, independent of any window.
    ///
    /// # Errors
    ///
    /// Throws when the geometry could not be serialized to a JavaScript object.
    pub fn geometry(&self) -> Result<JsValue, JsValue> {
        to_js(&geometry_of(self.session.diagram()))
    }

    /// Adds `shape` to the front of the drawing order, records a step and answers the
    /// id the diagram assigned.
    ///
    /// # Errors
    ///
    /// Throws when the shape is malformed, carrying the deserialization message, and
    /// leaves the session and its history exactly as they were.
    pub fn add(&mut self, shape: JsValue) -> Result<JsValue, JsValue> {
        let shape: ShapeInput =
            serde_wasm_bindgen::from_value(shape).map_err(|error| thrown(&error.to_string()))?;
        let (session, id) = add_shape(&self.session, shape.into());
        self.session = session;
        Ok(JsValue::from(ordinal_of(id)))
    }

    /// Gives the step behind the position back, answering the id it touched,
    /// `"whole"` for a whole-diagram step, or `null` at the oldest position.
    pub fn undo(&mut self) -> JsValue {
        let (session, affected) = undo_session(&self.session);
        self.session = session;
        affected_to_js(affected)
    }

    /// Carries the step ahead of the position out again, answering the id it touched,
    /// `"whole"` for a whole-diagram step, or `null` at the newest position.
    pub fn redo(&mut self) -> JsValue {
        let (session, affected) = redo_session(&self.session);
        self.session = session;
        affected_to_js(affected)
    }

    /// Whether there is a step behind the position.
    #[wasm_bindgen(js_name = canUndo)]
    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.session.can_undo()
    }

    /// Whether there is a step ahead of the position.
    #[wasm_bindgen(js_name = canRedo)]
    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.session.can_redo()
    }

    /// The diagram that stands now, as description text.
    ///
    /// # Errors
    ///
    /// Throws when the diagram could not be serialized.
    pub fn serialize(&self) -> Result<String, JsValue> {
        serialize_session(&self.session).map_err(|message| thrown(&message))
    }

    /// The current diagram as a fresh plain object in drawing order, independent of
    /// the session and its history.
    ///
    /// # Errors
    ///
    /// Throws when the snapshot could not be serialized to a JavaScript object.
    pub fn describe(&self) -> Result<JsValue, JsValue> {
        to_js(&describe_session(&self.session))
    }

    /// Draws the diagram that stands now into `window`, answering the text and who
    /// decided each cell.
    ///
    /// # Errors
    ///
    /// Throws when the window is malformed, carrying the message that names the field
    /// that is wrong.
    pub fn render(&self, window: JsValue) -> Result<JsValue, JsValue> {
        let window: WindowRect =
            serde_wasm_bindgen::from_value(window).map_err(|error| thrown(&error.to_string()))?;
        let picture = render_session(&self.session, window).map_err(|message| thrown(&message))?;
        to_js(&picture)
    }

    /// The footprint of the diagram that stands now: the smallest and largest
    /// coordinates its drawing stamps, or `null` when nothing was stamped.
    ///
    /// The answer is measured on each call, never cached. Its span can reach
    /// 65536 cells, which no `WindowRect` holds.
    ///
    /// # Errors
    ///
    /// Throws when the footprint could not be serialized to a JavaScript object.
    pub fn footprint(&self) -> Result<JsValue, JsValue> {
        to_js(&footprint_session(&self.session))
    }
}

/// Opens description text as a session with an empty history.
fn open_description(json: &str) -> Result<Session, String> {
    parse_description(json)
        .map(Session::new)
        .map_err(|error| error.to_string())
}

/// Opens the diagram held by an object without recording any editing steps.
fn open_object_description(description: Description) -> Session {
    Session::new(description.into())
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = Object, js_name = getPrototypeOf, catch)]
    fn get_prototype_of(object: &JsValue) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(thread_local_v2, js_namespace = Object, js_name = prototype)]
    static OBJECT_PROTOTYPE: JsValue;

    #[wasm_bindgen(thread_local_v2, js_name = Object)]
    static OBJECT_CONSTRUCTOR: JsValue;

    #[wasm_bindgen(js_namespace = Object, js_name = getOwnPropertyDescriptor, catch)]
    fn own_property_descriptor(object: &JsValue, key: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = Reflect, js_name = get, catch)]
    fn get_property(object: &JsValue, key: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = ["Function", "prototype", "toString"], js_name = call, catch)]
    fn function_source(function: &JsValue) -> Result<String, JsValue>;
}

/// Unlike serde's object reader, this excludes an array or class instance as the
/// description envelope. A realm has its own `Object.prototype`: accept it by
/// recognizing its intrinsic constructor, not by comparing prototype identities
/// across realms. A null-prototype record needs no constructor at all.
fn is_plain_object(input: &JsValue) -> Result<bool, JsValue> {
    if !input.is_object() || input.is_array() {
        return Ok(false);
    }
    let prototype = get_prototype_of(input)?;
    if prototype.is_null() || OBJECT_PROTOTYPE.with(|object| *object == prototype) {
        return Ok(true);
    }
    if !get_prototype_of(&prototype)?.is_null() {
        return Ok(false);
    }

    // Use the prototype's own data property, not an inherited constructor or a
    // getter. A custom prototype can name Object, but cannot be its prototype.
    let descriptor = own_property_descriptor(&prototype, "constructor")?;
    if descriptor.is_undefined() {
        return Ok(false);
    }
    let constructor = get_property(&descriptor, "value")?;
    Ok(constructor.is_function()
        && function_source(&constructor)? == OBJECT_CONSTRUCTOR.with(function_source)?
        && get_property(&constructor, "prototype")? == prototype)
}

/// The canonical description text of the diagram a session holds now.
fn serialize_session(session: &Session) -> Result<String, String> {
    serialize_description(session.diagram()).map_err(|error| error.to_string())
}

/// The session `perform` leaves beside the answer it gives: `Some(session)` when the
/// command applied and recorded one step, `None` when nothing changed or the command
/// was invalid, so the caller keeps the session it already held.
fn perform_result(outcome: PerformOutcome) -> (Option<Session>, PerformResultOutput) {
    match outcome {
        PerformOutcome::Applied { session, affected } => (
            Some(session),
            PerformResultOutput::Applied {
                affected: affected.into(),
            },
        ),
        PerformOutcome::Noop => (None, PerformResultOutput::Noop),
        PerformOutcome::Invalid(error) => (
            None,
            PerformResultOutput::Invalid {
                reason: error.to_string(),
            },
        ),
    }
}

/// The answer `preview` gives for `outcome` in `window`: the picture and geometry are
/// read from the diagram the command would leave, never from the session it stands on.
fn preview_result(outcome: PreviewOutcome, window: Window) -> PreviewResultOutput {
    match outcome {
        PreviewOutcome::Applied { diagram, affected } => PreviewResultOutput::Applied {
            affected: affected.into(),
            picture: render_diagram(&diagram, window),
            geometry: geometry_of(&diagram),
        },
        PreviewOutcome::Noop => PreviewResultOutput::Noop,
        PreviewOutcome::Invalid(error) => PreviewResultOutput::Invalid {
            reason: error.to_string(),
        },
    }
}

/// The deepest `batch` nesting the wire accepts: deeper values throw before serde's
/// recursive reader can exhaust the stack, while the editing layer refuses anything
/// deeper than its own limit as `invalid`.
const WIRE_BATCH_DEPTH: usize = 64;

/// Refuses the two wire shapes serde's field checks cannot, at any depth: an `import`
/// whose `diagram` is not a plain description object, and a `batch` nested deeper than
/// the wire limit. 64 levels of nesting are read and handed to the editing layer, one
/// more is a wire error.
fn check_wire_command_at(command: &JsValue, depth: usize) -> Result<(), JsValue> {
    if !command.is_object() || command.is_array() {
        return Ok(());
    }
    match get_property(command, "kind")?.as_string().as_deref() {
        Some("import") => {
            let diagram = get_property(command, "diagram")?;
            if !is_plain_object(&diagram)? {
                return Err(thrown("`diagram` must be a plain description object"));
            }
        }
        Some("batch") => {
            if depth > WIRE_BATCH_DEPTH {
                return Err(thrown(
                    "`commands`: batch nesting exceeds the wire limit of 64 levels",
                ));
            }
            let commands = get_property(command, "commands")?;
            if commands.is_array() {
                for index in 0..js_array_length(&commands)? {
                    let child = get_property(&commands, &index.to_string())?;
                    check_wire_command_at(&child, depth + 1)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// The length of a JavaScript array, read with `Reflect.get` so this crate needs no
/// `js-sys` dependency.
fn js_array_length(array: &JsValue) -> Result<usize, JsValue> {
    let length = get_property(array, "length")?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok(length.as_f64().map_or(0, |value| value as usize))
}

/// Adds `shape` and answers the session it leaves beside the id the diagram assigned.
fn add_shape(session: &Session, shape: DiagramShape) -> (Session, ShapeId) {
    session.add(shape)
}

/// Gives the step behind the position back, answering the scope it touched.
fn undo_session(session: &Session) -> (Session, Option<Affected>) {
    if session.can_undo() {
        (session.undo(), session.affected_by_undo())
    } else {
        (session.clone(), None)
    }
}

/// Carries the step ahead of the position out again, answering the scope it touched.
fn redo_session(session: &Session) -> (Session, Option<Affected>) {
    if session.can_redo() {
        (session.redo(), session.affected_by_redo())
    } else {
        (session.clone(), None)
    }
}

/// Draws the diagram the session holds now into the caller's window.
fn render_session(session: &Session, window: WindowRect) -> Result<RenderedPicture, String> {
    let window = window.window()?;
    Ok(render_diagram(session.diagram(), window))
}

/// An affected scope as a number for `One`, `"whole"` for `Whole`, or `null`
/// when there is no step.
fn affected_to_js(affected: Option<Affected>) -> JsValue {
    match affected {
        None => JsValue::NULL,
        Some(Affected::One(id)) => JsValue::from(ordinal_of(id)),
        Some(Affected::Whole) => JsValue::from_str("whole"),
    }
}

/// Serializes a value at this boundary with missing fields as `null`, not
/// `undefined`: the facade promises `null` for an untouched owner, for an unresolved
/// connector endpoint, for an `anchorCell` that has no reference anchor (a free
/// point), for an id that a call has none of, and for an empty footprint at the root
/// of the answer.
fn to_js<T>(value: &T) -> Result<JsValue, JsValue>
where
    T: Serialize,
{
    // A flattened entry is serialized by serde as a map, but is a plain object
    // in the facade, just like the surrounding description struct.
    let serializer = serde_wasm_bindgen::Serializer::new()
        .serialize_missing_as_null(true)
        .serialize_maps_as_objects(true);
    value
        .serialize(&serializer)
        .map_err(|error| thrown(&error.to_string()))
}

/// A refusal as a JavaScript `Error`, so a caller's `catch` finds `message` and
/// `instanceof Error` holds the way TypeScript callers expect — a bare string throw
/// would leave both to whoever stringifies the catch.
fn thrown(message: &str) -> JsValue {
    JsValue::from(JsError::new(message))
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;

    use monospace_core::{Direction, Pos, Size, Stroke, Terminal as CoreTerminal, Text};
    use monospace_diagram::{Anchor, Delta, End, Shape as DiagramShape, ShapeId};
    use monospace_editing::{Affected, Command as EditingCommand};

    use super::{
        CommandInput, Description, FootprintDescription, RenderedPicture, ShapeGeometryOutput,
        ShapeInput, WindowRect, add_shape, describe_session, footprint_description,
        footprint_session, geometry_description, geometry_of, open_description,
        open_object_description, redo_session, render_description, render_session,
        serialize_session, undo_session,
    };

    /// Carries `command` out the way the boundary reads a `PerformOutcome`: the session
    /// it leaves and the scope of the recorded step, `None` for a no-op, or the refusal
    /// for an invalid command.
    fn perform_command(
        session: &monospace_editing::Session,
        command: EditingCommand,
    ) -> Result<(monospace_editing::Session, Option<Affected>), monospace_editing::CommandError>
    {
        match session.try_perform(command) {
            monospace_editing::PerformOutcome::Applied { session, affected } => {
                Ok((session, Some(affected)))
            }
            monospace_editing::PerformOutcome::Noop => Ok((session.clone(), None)),
            monospace_editing::PerformOutcome::Invalid(error) => Err(error),
        }
    }

    /// An identity of the ordinal a test writes.
    fn id(ordinal: u16) -> ShapeId {
        ShapeId::new(NonZeroU16::new(ordinal).expect("a test ordinal is nonzero"))
    }

    /// A displacement in the screen axes.
    fn delta(dx: i16, dy: i16) -> Delta {
        Delta { dx, dy }
    }

    /// The stroke every test figure is drawn in unless it says otherwise.
    fn light() -> Stroke {
        Stroke::from("light")
    }

    /// A box at `x`, with the smallest size the description's example uses.
    fn box_at(x: i16) -> DiagramShape {
        DiagramShape::Box {
            at: Pos { x, y: 0 },
            size: Size {
                width: 3,
                height: 2,
            },
            stroke: light(),
            fill: None,
            text: None,
        }
    }

    #[allow(clippy::too_many_lines, clippy::match_same_arms)]
    /// Compares two editing commands without relying on `Debug` or `PartialEq` on `Command`.
    fn same_editing_command(a: &EditingCommand, b: &EditingCommand) -> bool {
        match (a, b) {
            (
                EditingCommand::Move { id: a_id, by: a_by },
                EditingCommand::Move { id: b_id, by: b_by },
            ) => a_id == b_id && a_by == b_by,
            (
                EditingCommand::Resize { id: a_id, by: a_by },
                EditingCommand::Resize { id: b_id, by: b_by },
            ) => a_id == b_id && a_by == b_by,
            (EditingCommand::RotateLine { id: a_id }, EditingCommand::RotateLine { id: b_id }) => {
                a_id == b_id
            }
            (
                EditingCommand::SetStroke {
                    id: a_id,
                    stroke: a_stroke,
                },
                EditingCommand::SetStroke {
                    id: b_id,
                    stroke: b_stroke,
                },
            ) => a_id == b_id && a_stroke == b_stroke,
            (
                EditingCommand::SetText {
                    id: a_id,
                    text: a_text,
                },
                EditingCommand::SetText {
                    id: b_id,
                    text: b_text,
                },
            ) => a_id == b_id && a_text == b_text,
            (
                EditingCommand::InvertTerminals { id: a_id },
                EditingCommand::InvertTerminals { id: b_id },
            ) => a_id == b_id,
            (
                EditingCommand::MoveEndpoint {
                    id: a_id,
                    end: a_end,
                    by: a_by,
                    out: a_out,
                },
                EditingCommand::MoveEndpoint {
                    id: b_id,
                    end: b_end,
                    by: b_by,
                    out: b_out,
                },
            ) => a_id == b_id && a_end == b_end && a_by == b_by && a_out == b_out,
            (
                EditingCommand::ResetEndpoint {
                    id: a_id,
                    end: a_end,
                },
                EditingCommand::ResetEndpoint {
                    id: b_id,
                    end: b_end,
                },
            ) => a_id == b_id && a_end == b_end,
            (
                EditingCommand::SetEndpointTerminal {
                    id: a_id,
                    end: a_end,
                    terminal: a_terminal,
                },
                EditingCommand::SetEndpointTerminal {
                    id: b_id,
                    end: b_end,
                    terminal: b_terminal,
                },
            ) => a_id == b_id && a_end == b_end && a_terminal == b_terminal,
            (
                EditingCommand::DetachEndpoint {
                    id: a_id,
                    end: a_end,
                },
                EditingCommand::DetachEndpoint {
                    id: b_id,
                    end: b_end,
                },
            ) => a_id == b_id && a_end == b_end,
            (
                EditingCommand::SetEndpointLeaving {
                    id: a_id,
                    end: a_end,
                    leaving: a_leaving,
                },
                EditingCommand::SetEndpointLeaving {
                    id: b_id,
                    end: b_end,
                    leaving: b_leaving,
                },
            ) => a_id == b_id && a_end == b_end && a_leaving == b_leaving,
            (
                EditingCommand::Hang {
                    id: a_id,
                    end: a_end,
                    target: a_target,
                    anchor: a_anchor,
                },
                EditingCommand::Hang {
                    id: b_id,
                    end: b_end,
                    target: b_target,
                    anchor: b_anchor,
                },
            ) => a_id == b_id && a_end == b_end && a_target == b_target && a_anchor == b_anchor,
            (EditingCommand::Forward { id: a_id }, EditingCommand::Forward { id: b_id }) => {
                a_id == b_id
            }
            (EditingCommand::Backward { id: a_id }, EditingCommand::Backward { id: b_id }) => {
                a_id == b_id
            }
            (EditingCommand::ToFront { id: a_id }, EditingCommand::ToFront { id: b_id }) => {
                a_id == b_id
            }
            (EditingCommand::ToBack { id: a_id }, EditingCommand::ToBack { id: b_id }) => {
                a_id == b_id
            }
            (EditingCommand::Add { shape: a_shape }, EditingCommand::Add { shape: b_shape }) => {
                a_shape == b_shape
            }
            (EditingCommand::Remove { id: a_id }, EditingCommand::Remove { id: b_id }) => {
                a_id == b_id
            }
            (EditingCommand::Clear, EditingCommand::Clear) => true,
            (
                EditingCommand::Import { diagram: a_diagram },
                EditingCommand::Import { diagram: b_diagram },
            ) => {
                a_diagram.next_id() == b_diagram.next_id()
                    && a_diagram.shapes().eq(b_diagram.shapes())
            }
            (
                EditingCommand::SetEndpointPoint {
                    id: a_id,
                    end: a_end,
                    at: a_at,
                    leaving: a_leaving,
                },
                EditingCommand::SetEndpointPoint {
                    id: b_id,
                    end: b_end,
                    at: b_at,
                    leaving: b_leaving,
                },
            ) => a_id == b_id && a_end == b_end && a_at == b_at && a_leaving == b_leaving,
            (
                EditingCommand::Batch {
                    commands: a_commands,
                },
                EditingCommand::Batch {
                    commands: b_commands,
                },
            ) => {
                a_commands.len() == b_commands.len()
                    && a_commands
                        .iter()
                        .zip(b_commands)
                        .all(|(a, b)| same_editing_command(a, b))
            }
            _ => false,
        }
    }

    /// The drawing #454's example renders from the object: two filled boxes, a
    /// connector hung from the second to the first, and a captioned box.
    const DRAWING: &str = r#"{
        "next_id": 28,
        "shapes": [
            { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 },
              "size": { "width": 4, "height": 3 }, "stroke": "light", "fill": "░" },
            { "kind": "box", "id": 3, "at": { "x": 46, "y": 17 },
              "size": { "width": 15, "height": 12 }, "stroke": "light", "fill": "░" },
            { "kind": "connector", "id": 10,
              "from": { "at": { "kind": "reference", "shape": 3, "anchor": "right",
                                "offset": { "dx": 0, "dy": 0 } },
                        "terminal": { "kind": "arm" } },
              "to": { "at": { "kind": "reference", "shape": 1, "anchor": "bottom",
                              "offset": { "dx": 1, "dy": 0 }, "out": 1 },
                      "terminal": { "kind": "symbol", "style": "solid" } },
              "stroke": "light" },
            { "kind": "box", "id": 27, "at": { "x": 0, "y": 15 },
              "size": { "width": 27, "height": 6 }, "stroke": "light",
              "text": "Hello\nWorld!" }
        ]
    }"#;

    /// A forward reference, an explicit zero `out`, an omitted `offset`, and a
    /// repeated id whose replacement precedes the last line in drawing order.
    const ORDERED_DRAWING: &str = r#"{
        "next_id": 2,
        "shapes": [
            { "kind": "connector", "id": 8, "stroke": "light",
              "from": { "at": { "kind": "reference", "shape": 2, "anchor": "right", "out": 0 },
                        "terminal": { "kind": "symbol", "style": "solid" } },
              "to": { "at": { "kind": "point", "x": 9, "y": 1 }, "leaving": "left",
                      "terminal": { "kind": "glyph", "glyph": "◀" } } },
            { "kind": "box", "id": 2, "at": { "x": 9, "y": 0 },
              "size": { "width": 4, "height": 3 }, "stroke": "light" },
            { "kind": "line", "id": 1, "at": { "x": 0, "y": 0 }, "len": 3,
              "orientation": "horizontal", "stroke": "double" },
            { "kind": "box", "id": 2, "at": { "x": 0, "y": 0 },
              "size": { "width": 4, "height": 3 }, "stroke": "light" }
        ]
    }"#;

    /// A connector whose endpoints face away from each other around an obstacle box.
    /// The declared shapes span x 0..=6 and y 0..=0, and the route starts one cell
    /// left of its `from` endpoint and ends one cell right of its `to` endpoint.
    const ROUTED: &str = r#"{
        "next_id": 3,
        "shapes": [
            { "kind": "box", "id": 1, "at": { "x": 2, "y": 0 },
              "size": { "width": 3, "height": 1 }, "stroke": "light", "fill": "░" },
            { "kind": "connector", "id": 2,
              "from": { "at": { "kind": "point", "x": 0, "y": 0 }, "leaving": "left",
                        "terminal": { "kind": "arm" } },
              "to": { "at": { "kind": "point", "x": 6, "y": 0 }, "leaving": "right",
                      "terminal": { "kind": "arm" } },
              "stroke": "light" }
        ]
    }"#;

    fn object_session(fixture: &str) -> monospace_editing::Session {
        let dto: Description = serde_json::from_str(fixture).expect("valid description DTO");
        open_object_description(dto)
    }

    #[test]
    fn an_object_description_opens_the_same_diagram_as_its_json_text() {
        for fixture in [r#"{"next_id":1,"shapes":[]}"#, DRAWING, ORDERED_DRAWING] {
            let object = object_session(fixture);
            let text = open_description(fixture).expect("valid description text");
            assert_eq!(serialize_session(&object), serialize_session(&text));
        }

        let ordered = object_session(ORDERED_DRAWING);
        let shapes: Vec<_> = ordered.diagram().shapes().map(|(id, _)| id).collect();
        assert_eq!(shapes, [id(8), id(2), id(1)]);
        let window = WindowRect {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 3.0,
        };
        let picture = render_session(&ordered, window).expect("draw in a valid window");
        assert_eq!(picture.owners[0][0], Some(1), "the last figure wins");
    }

    #[test]
    fn an_opened_object_starts_with_no_history() {
        let session = object_session(ORDERED_DRAWING);
        assert!(!session.can_undo());
        assert!(!session.can_redo());
        let (edited, added) = add_shape(&session, box_at(8));
        assert_eq!(added, id(3), "allocation skips the held next id, 2");
        assert_eq!(describe_session(&edited).next_id.get(), 4);
        assert_eq!(describe_session(&edited).shapes.len(), 4);
        assert_eq!(describe_session(&edited.undo()), describe_session(&session));
    }

    #[test]
    fn describe_answers_the_canonical_object_of_the_diagram() {
        for fixture in [DRAWING, ORDERED_DRAWING] {
            let session = object_session(fixture);
            let snapshot = describe_session(&session);
            let serialized = serialize_session(&session).expect("diagram serializes");
            let expected: serde_json::Value = serde_json::from_str(&serialized).unwrap();
            assert_eq!(serde_json::to_value(&snapshot).unwrap(), expected);
            assert_eq!(describe_session(&session), snapshot);
        }

        let value =
            serde_json::to_value(describe_session(&object_session(ORDERED_DRAWING))).unwrap();
        let reference = &value["shapes"][0]["from"];
        assert!(reference.get("leaving").is_none());
        assert!(reference["at"].get("out").is_none());
        assert_eq!(
            reference["at"]["offset"],
            serde_json::json!({"dx": 0, "dy": 0})
        );
        let unfilled_box = &value["shapes"][1];
        assert!(unfilled_box.get("fill").is_none());
        assert!(unfilled_box.get("text").is_none());
    }

    #[test]
    fn mutating_a_described_object_does_not_change_the_session() {
        let session = object_session(DRAWING);
        let original = describe_session(&session);
        let mut snapshot = describe_session(&session);
        let ShapeInput::Box { at, .. } = &mut snapshot.shapes[0].shape else {
            panic!("first shape is a box");
        };
        at.x += 1;
        snapshot.shapes.pop();
        assert_ne!(snapshot, original);
        assert_eq!(describe_session(&session), original);
    }

    fn object_refusal(value: serde_json::Value) -> String {
        let error = serde_json::from_value::<Description>(value).expect_err("refused object");
        error.to_string()
    }

    #[test]
    fn a_zero_next_id_in_an_object_description_is_refused_by_name() {
        let error = object_refusal(serde_json::json!({"next_id": 0, "shapes": []}));
        assert!(error.contains("`next_id`"), "{error}");
    }

    #[test]
    fn a_malformed_object_description_is_refused_by_field_name() {
        use serde_json::json;

        let drawing: serde_json::Value = serde_json::from_str(ORDERED_DRAWING).unwrap();
        for (parent, key, replacement) in [
            ("", "next_id", None),
            ("", "next_id", Some(json!(65_536))),
            ("", "shapes", None),
            ("/shapes/1", "id", None),
            ("/shapes/1", "id", Some(json!(0))),
            ("/shapes/1", "id", Some(json!(65_536))),
            ("/shapes/1", "kind", Some(json!("triangle"))),
            ("/shapes/0/from/at", "kind", Some(json!("relative"))),
            ("/shapes/0/from/terminal", "kind", Some(json!("dot"))),
            ("/shapes/0/from/at", "shape", Some(json!(0))),
            ("/shapes/0/from/at", "out", Some(json!(-32_769))),
            ("/shapes/0/from", "leaving", Some(json!("right"))),
            ("/shapes/0/to", "leaving", None),
            ("/shapes/0/to/terminal", "glyph", Some(json!("ab"))),
            ("/shapes/1/at", "x", Some(json!(32_768))),
            ("/shapes/1/size", "width", Some(json!(-1))),
            ("/shapes/2", "len", Some(json!(1.5))),
            ("/shapes/1", "fill", Some(json!("ab"))),
            ("/shapes/1", "text", Some(json!("a\tb"))),
        ] {
            let mut value = drawing.clone();
            let fields = value.pointer_mut(parent).unwrap().as_object_mut().unwrap();
            if let Some(replacement) = replacement {
                fields.insert(key.into(), replacement);
            } else {
                fields.remove(key);
            }
            let error = object_refusal(value);
            assert!(
                error.contains(&format!("`{key}`")),
                "{parent}/{key}: {error}"
            );
        }
    }

    /// A footprint of the two corners a test names, spelled as the DTO spells it.
    fn footprint(min: (i16, i16), max: (i16, i16)) -> FootprintDescription {
        FootprintDescription {
            min: Pos { x: min.0, y: min.1 }.into(),
            max: Pos { x: max.0, y: max.1 }.into(),
        }
    }

    /// Measures `description` JSON text the way the boundary does: deserialize the
    /// `Description` DTO, then measure it through the footprint helper.
    fn footprint_json(description: &str) -> Result<Option<FootprintDescription>, String> {
        let description: Description =
            serde_json::from_str(description).map_err(|error| error.to_string())?;
        Ok(footprint_description(description))
    }

    /// Renders `description` JSON text into `window` JSON text, the way the boundary
    /// does: deserialize both, then draw once.
    fn render_json(description: &str, window: &str) -> Result<RenderedPicture, String> {
        let description: Description =
            serde_json::from_str(description).map_err(|error| error.to_string())?;
        let window: WindowRect = serde_json::from_str(window).map_err(|error| error.to_string())?;
        render_description(description, window)
    }

    /// The refusal a malformed description or window hands back, named and whole.
    fn refusal(description: &str, window: &str) -> String {
        match render_json(description, window) {
            Ok(_) => panic!("a malformed call must be refused"),
            Err(error) => error,
        }
    }

    /// Every (description, window, needle) case refused, its message carrying the
    /// words the needle names.
    fn assert_refusals(cases: &[(&str, &str, &str)]) {
        for (description, window, needle) in cases {
            let error = refusal(description, window);
            assert!(
                error.contains(needle),
                "the refusal {error:?} must carry {needle:?}"
            );
        }
    }

    /// Rule 1 — rendering an object answers the text of its shapes drawn into the
    /// given window, and an owners grid of exactly height rows of width entries
    /// aligned with that text: the example's filled interior cell at row 2, column 2 of
    /// a window starting at (-1, -1) is the first box's cell, decided by shape 1.
    #[test]
    fn rendering_an_object_answers_the_text_and_owners_of_its_window() {
        let picture = render_json(
            DRAWING,
            r#"{ "x": -1, "y": -1, "width": 62, "height": 31 }"#,
        )
        .expect("the example drawing renders");

        assert_eq!(picture.owners.len(), 31, "one owners row per window row");
        assert!(
            picture.owners.iter().all(|row| row.len() == 62),
            "one owners entry per window column"
        );
        assert_eq!(
            picture.text.lines().count(),
            31,
            "one text line per window row"
        );
        assert_eq!(
            picture.owners[2][2],
            Some(1),
            "a filled interior cell of the first box is decided by shape 1"
        );
        assert_eq!(
            picture.owners[0][0], None,
            "a cell no shape reached answers null"
        );
    }

    /// Rule 2 — a cell several shapes wrote answers the front-most of them; array
    /// order is drawing order, so the last entry decides a shared cell.
    #[test]
    fn the_front_most_shape_decides_a_shared_cell() {
        let description = r#"{
            "next_id": 3,
            "shapes": [
                { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 },
                  "size": { "width": 4, "height": 3 }, "stroke": "light", "fill": "░" },
                { "kind": "box", "id": 2, "at": { "x": 2, "y": 1 },
                  "size": { "width": 4, "height": 3 }, "stroke": "light", "fill": "░" }
            ]
        }"#;

        let picture = render_json(
            description,
            r#"{ "x": 0, "y": 0, "width": 6, "height": 4 }"#,
        )
        .expect("two overlapping boxes render");

        assert_eq!(
            picture.owners[1][2],
            Some(2),
            "the second box is front-most where the two overlap"
        );
        assert_eq!(
            picture.owners[0][0],
            Some(1),
            "where only the first box wrote, it still decides"
        );
    }

    /// Rule 4 — entries are held under the ids they carry, in the order written: a
    /// repeated id replaces the earlier figure in its place, so the first box's cells
    /// answer null and only the replacement draws.
    #[test]
    fn a_repeated_identity_replaces_in_its_place() {
        let description = r#"{
            "next_id": 2,
            "shapes": [
                { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 },
                  "size": { "width": 4, "height": 3 }, "stroke": "light", "fill": "░" },
                { "kind": "box", "id": 1, "at": { "x": 6, "y": 0 },
                  "size": { "width": 4, "height": 3 }, "stroke": "light" }
            ]
        }"#;

        let picture = render_json(
            description,
            r#"{ "x": 0, "y": 0, "width": 10, "height": 3 }"#,
        )
        .expect("a repeated identity renders its replacement");

        assert_eq!(
            picture.owners[0][0], None,
            "the replaced box wrote nothing that stands"
        );
        assert_eq!(
            picture.owners[0][6],
            Some(1),
            "the replacement box draws under the same identity"
        );
    }

    /// Rule 3 — the same description and window answer the same picture on every
    /// call: no state is held, and a refusal between two calls changes neither.
    #[test]
    fn the_same_call_answers_the_same_picture_after_a_refusal() {
        let window = r#"{ "x": 0, "y": 0, "width": 4, "height": 3 }"#;
        let first = render_json(DRAWING, window).expect("the drawing renders");

        let refused = refusal(r#"{ "next_id": 0, "shapes": [] }"#, window);
        assert!(refused.contains("`next_id`"), "{refused}");

        let second = render_json(DRAWING, window).expect("the drawing renders again");
        assert_eq!(first, second, "nothing was remembered between the calls");
    }

    /// Rule 5 — a zero `next_id` compiles in TypeScript and is refused here, naming the
    /// field.
    #[test]
    fn a_zero_next_id_is_refused_by_name() {
        let error = refusal(
            r#"{ "next_id": 0, "shapes": [] }"#,
            r#"{ "x": 0, "y": 0, "width": 4, "height": 3 }"#,
        );

        assert!(error.contains("`next_id`"), "{error}");
    }

    /// Rule 5 — one malformed case per refusal the description DTOs can produce,
    /// each naming the field it was refused on (or the value serde names for an
    /// unknown kind).
    #[test]
    fn malformed_descriptions_are_refused_by_name() {
        let window = r#"{ "x": 0, "y": 0, "width": 8, "height": 4 }"#;
        let cases: &[(&str, &str, &str)] = &[
            // (description, window, the words the refusal must carry)
            ("{}", window, "missing field `next_id`"),
            (r#"{ "next_id": 1 }"#, window, "missing field `shapes`"),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "box", "at": { "x": 0, "y": 0 },
                    "size": { "width": 4, "height": 3 }, "stroke": "light" } ] }"#,
                window,
                "missing field `id`",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "triangle", "id": 1 } ] }"#,
                window,
                "triangle",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 0,
                    "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                    "stroke": "light" } ] }"#,
                window,
                "`id` is an ordinal",
            ),
            (
                r##"{ "next_id": 2, "shapes": [ { "kind": "box", "id": "#1",
                    "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                    "stroke": "light" } ] }"##,
                window,
                "`id` is an ordinal",
            ),
            (
                r#"{ "next_id": 70000, "shapes": [] }"#,
                window,
                "`next_id` is an ordinal",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
                    "at": { "x": 40000, "y": 0 }, "size": { "width": 4, "height": 3 },
                    "stroke": "light" } ] }"#,
                window,
                "expected i16",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
                    "at": { "x": 0, "y": 0 }, "size": { "width": 70000, "height": 3 },
                    "stroke": "light" } ] }"#,
                window,
                "expected u16",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
                    "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                    "stroke": "light", "fill": "ab" } ] }"#,
                window,
                "not exactly one grapheme cluster",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
                    "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                    "stroke": "light", "text": "a\tb" } ] }"#,
                window,
                "`text`",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "line", "id": 1,
                    "at": { "x": 0, "y": 0 }, "len": 3, "orientation": "diagonal",
                    "stroke": "light" } ] }"#,
                window,
                "diagonal",
            ),
        ];
        assert_refusals(cases);
    }

    /// Rule 5 — the endpoint refusals: a missing or misplaced `leaving`, a zero or
    /// unknown reference, an unknown terminal kind, a multi-grapheme glyph.
    #[test]
    fn malformed_endpoints_are_refused_by_name() {
        let window = r#"{ "x": 0, "y": 0, "width": 8, "height": 4 }"#;
        let cases: &[(&str, &str, &str)] = &[
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "connector", "id": 1,
                    "from": { "at": { "kind": "point", "x": 0, "y": 0 },
                              "terminal": { "kind": "arm" } },
                    "to": { "at": { "kind": "point", "x": 6, "y": 0 }, "leaving": "left",
                            "terminal": { "kind": "arm" } },
                    "stroke": "light" } ] }"#,
                window,
                "missing field `leaving`",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "connector", "id": 1,
                    "from": { "at": { "kind": "reference", "shape": 9, "anchor": "right" },
                              "leaving": "right", "terminal": { "kind": "arm" } },
                    "to": { "at": { "kind": "point", "x": 6, "y": 0 }, "leaving": "left",
                            "terminal": { "kind": "arm" } },
                    "stroke": "light" } ] }"#,
                window,
                "`leaving`",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "connector", "id": 1,
                    "from": { "at": { "kind": "reference", "shape": 0, "anchor": "right" },
                              "terminal": { "kind": "arm" } },
                    "to": { "at": { "kind": "point", "x": 6, "y": 0 }, "leaving": "left",
                            "terminal": { "kind": "arm" } },
                    "stroke": "light" } ] }"#,
                window,
                "`shape` is an ordinal",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "connector", "id": 1,
                    "from": { "at": { "kind": "reference", "shape": 9, "anchor": "corner" },
                              "terminal": { "kind": "arm" } },
                    "to": { "at": { "kind": "point", "x": 6, "y": 0 }, "leaving": "left",
                            "terminal": { "kind": "arm" } },
                    "stroke": "light" } ] }"#,
                window,
                "corner",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "connector", "id": 1,
                    "from": { "at": { "kind": "point", "x": 0, "y": 0 }, "leaving": "right",
                              "terminal": { "kind": "glyph", "glyph": "ab" } },
                    "to": { "at": { "kind": "point", "x": 6, "y": 0 }, "leaving": "left",
                            "terminal": { "kind": "arm" } },
                    "stroke": "light" } ] }"#,
                window,
                "not exactly one grapheme cluster",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "connector", "id": 1,
                    "from": { "at": { "kind": "point", "x": 0, "y": 0 }, "leaving": "right",
                              "terminal": { "kind": "dot" } },
                    "to": { "at": { "kind": "point", "x": 6, "y": 0 }, "leaving": "left",
                            "terminal": { "kind": "arm" } },
                    "stroke": "light" } ] }"#,
                window,
                "dot",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "connector", "id": 1,
                    "from": { "at": { "kind": "point", "x": 0, "y": 0 }, "leaving": "right" },
                    "to": { "at": { "kind": "point", "x": 6, "y": 0 }, "leaving": "left",
                            "terminal": { "kind": "arm" } },
                    "stroke": "light" } ] }"#,
                window,
                "missing field `terminal`",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
                    "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 } } ] }"#,
                window,
                "missing field `stroke`",
            ),
        ];
        assert_refusals(cases);
    }

    /// Rule 5 — the window refusals: a negative or non-integer size, a coordinate
    /// outside the model's range, a missing field — each naming its field.
    #[test]
    fn malformed_windows_are_refused_by_name() {
        let empty = r#"{ "next_id": 1, "shapes": [] }"#;
        let cases: &[(&str, &str, &str)] = &[
            (
                empty,
                r#"{ "x": 0, "y": 0, "width": -1, "height": 3 }"#,
                "`width`",
            ),
            (
                empty,
                r#"{ "x": 0, "y": 0, "width": 4, "height": 1.5 }"#,
                "`height`",
            ),
            (
                empty,
                r#"{ "x": 40000, "y": 0, "width": 4, "height": 3 }"#,
                "`x`",
            ),
            (
                empty,
                r#"{ "y": 0, "width": 4, "height": 3 }"#,
                "missing field `x`",
            ),
        ];
        assert_refusals(cases);
    }

    /// A malformed `setEndpointPoint.leaving` is refused naming `leaving`, not as a
    /// bare serde variant or type error.
    #[test]
    fn a_malformed_set_endpoint_point_leaving_is_refused_by_name() {
        for leaving in [r#""diagonal""#, "123"] {
            let wire = format!(
                r#"{{ "kind": "setEndpointPoint", "id": 1, "end": "from",
                     "at": {{ "x": 0, "y": 0 }}, "leaving": {leaving} }}"#
            );
            let error = serde_json::from_str::<CommandInput>(&wire)
                .expect_err("a malformed leaving must be refused");
            let message = error.to_string();
            assert!(
                message.contains("`leaving`"),
                "error for {wire} did not name `leaving`: {message}"
            );
        }
    }

    /// Malformed `setEndpointPoint` and `batch` commands are refused before any
    /// session change, naming the offending field or subcommand.
    #[test]
    fn malformed_new_commands_are_refused() {
        let session = object_session(
            r#"{ "next_id": 2, "shapes": [{ "kind": "box", "id": 1,
                "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                "stroke": "light" }] }"#,
        );
        let before = serialize_session(&session).expect("the session serializes");

        for (wire, needle) in [
            (
                r#"{ "kind": "setEndpointPoint", "id": 0, "end": "from",
                     "at": { "x": 0, "y": 0 } }"#,
                "`id`",
            ),
            (
                r#"{ "kind": "setEndpointPoint", "id": 1, "end": "from",
                     "at": { "x": 0, "y": 0.5 } }"#,
                "`y`",
            ),
            (
                r#"{ "kind": "setEndpointPoint", "id": 1, "end": "from" }"#,
                "missing field `at`",
            ),
            (
                r#"{ "kind": "batch", "commands": {} }"#,
                "expected a sequence",
            ),
            (
                r#"{ "kind": "batch", "commands": [
                     { "kind": "move", "id": 0, "by": { "dx": 1, "dy": 0 } }
                   ] }"#,
                "`id`",
            ),
            (
                r#"{ "kind": "batch", "commands": [{ "kind": "teleport" }] }"#,
                "teleport",
            ),
        ] {
            let error = serde_json::from_str::<CommandInput>(wire)
                .expect_err("a malformed command must be refused");
            let message = error.to_string();
            assert!(
                message.contains(needle),
                "error for {wire} did not name {needle}: {message}"
            );
        }

        assert_eq!(
            serialize_session(&session).expect("the session still serializes"),
            before
        );
    }

    /// `preview` refuses a malformed window naming the field before evaluating any
    /// command, exactly as `render` does.
    #[test]
    fn preview_refuses_malformed_windows_by_field_name() {
        for (window, needle) in [
            (r#"{ "x": 0, "y": 0, "width": -1, "height": 3 }"#, "`width`"),
            (
                r#"{ "x": 0, "y": 0, "width": 4, "height": 1.5 }"#,
                "`height`",
            ),
            (r#"{ "x": 40000, "y": 0, "width": 4, "height": 3 }"#, "`x`"),
            (r#"{ "y": 0, "width": 4, "height": 3 }"#, "`x`"),
        ] {
            let error = match serde_json::from_str::<WindowRect>(window) {
                Ok(rect) => rect
                    .window()
                    .expect_err("a malformed window must be refused"),
                Err(error) => error.to_string(),
            };
            assert!(
                error.contains(needle),
                "window {window} did not name {needle}: {error}"
            );
        }
    }

    /// Rule 8 — an unknown command kind, a missing field, a zero identity and an
    /// unknown shape kind are refused by the deserializer, and a session asked nothing
    /// is unchanged.
    #[test]
    fn a_malformed_command_throws_and_changes_nothing() {
        let opened = open_description(
            r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
                "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                "stroke": "light" } ] }"#,
        )
        .expect("the opened drawing is valid");
        let before = serialize_session(&opened).expect("the opened drawing serializes");

        for command in [
            r#"{ "kind": "teleport", "id": 1 }"#,
            r#"{ "kind": "move", "id": 0, "by": { "dx": 1, "dy": 0 } }"#,
            r#"{ "kind": "move", "id": 1 }"#,
            r#"{ "kind": "add", "shape": { "kind": "triangle" } }"#,
        ] {
            assert!(
                serde_json::from_str::<CommandInput>(command).is_err(),
                "{command} must be refused"
            );
        }

        assert!(
            serde_json::from_str::<ShapeInput>(r#"{ "kind": "box", "size": null }"#).is_err(),
            "a malformed shape must be refused"
        );
        assert_eq!(
            serialize_session(&opened).expect("the session still serializes"),
            before,
            "a refused command must leave the session exactly as it was"
        );
    }

    /// Rule 1 — opening text `serialize` produced and serializing it back is the
    /// identity, history excluded.
    #[test]
    fn an_open_serialize_round_trip_is_the_identity() {
        let diagram = monospace_description::parse(
            r#"{ "next_id": 4, "shapes": [
                { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 },
                  "size": { "width": 4, "height": 3 }, "stroke": "light", "fill": "░" },
                { "kind": "line", "id": 3, "at": { "x": 5, "y": 0 }, "len": 3,
                  "orientation": "horizontal", "stroke": "double" } ] }"#,
        )
        .expect("the drawing parses");
        let canonical = monospace_description::serialize(&diagram).expect("the drawing serializes");

        let session = open_description(&canonical).expect("the canonical text opens");

        assert_eq!(
            serialize_session(&session).expect("the session serializes"),
            canonical
        );
    }

    /// Rules 2 and 4 — an empty diagram has nothing to undo or redo, `add` records one
    /// step, and undo and redo answer the figure it touched.
    #[test]
    fn undo_answers_the_step_it_gave_back() {
        let empty = open_description(r#"{ "next_id": 1, "shapes": [] }"#)
            .expect("an empty description opens");
        assert!(!empty.can_undo() && !empty.can_redo());
        let (unchanged, affected) = undo_session(&empty);
        assert_eq!(affected, None);
        assert_eq!(
            serialize_session(&unchanged).expect("the empty session serializes"),
            serialize_session(&empty).expect("the empty session serializes")
        );

        let (added, assigned) = add_shape(&empty, box_at(0));
        assert_eq!(assigned, id(1));
        assert!(added.can_undo() && !added.can_redo());

        let (undone, affected) = undo_session(&added);
        assert_eq!(affected, Some(Affected::One(id(1))));
        assert_eq!(
            serialize_session(&undone).expect("the undone session serializes"),
            r#"{
  "next_id": 1,
  "shapes": []
}
"#,
            "undo took the added figure back out"
        );

        let (redone, affected) = super::redo_session(&undone);
        assert_eq!(affected, Some(Affected::One(id(1))));
        assert_eq!(
            serialize_session(&redone).expect("the redone session serializes"),
            serialize_session(&added).expect("the added session serializes")
        );
    }

    /// Rule 3 — a command that changes nothing records no step, even after a step that
    /// touched the same id, and leaves the history exactly where it stood.
    #[test]
    fn a_command_that_changes_nothing_records_no_step() {
        let opened = open_description(
            r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
                "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                "stroke": "light" } ] }"#,
        )
        .expect("the opened drawing is valid");
        let opened_text = serialize_session(&opened).expect("the opened drawing serializes");

        let (moved, affected) = perform_command(
            &opened,
            EditingCommand::Move {
                id: id(1),
                by: delta(1, 0),
            },
        )
        .expect("a move of a figure the diagram holds changes it");
        assert_eq!(affected, Some(Affected::One(id(1))));
        let moved_text = serialize_session(&moved).expect("the moved drawing serializes");
        assert_ne!(moved_text, opened_text);

        let (silent, affected) = perform_command(
            &moved,
            EditingCommand::Move {
                id: id(1),
                by: delta(0, 0),
            },
        )
        .expect("a move of nothing is valid");
        assert_eq!(
            affected, None,
            "a change that gives the figure back is no step"
        );
        assert_eq!(
            serialize_session(&silent).expect("the silent session serializes"),
            moved_text
        );
        assert!(silent.can_undo() && !silent.can_redo());

        let missing = perform_command(
            &silent,
            EditingCommand::Move {
                id: id(99),
                by: delta(1, 0),
            },
        )
        .map(|_| ())
        .expect_err("a move of a figure the diagram does not hold is invalid");
        assert_eq!(
            missing.to_string(),
            "shape 99 not found",
            "the refusal names the missing figure"
        );
        assert!(
            silent.can_undo() && !silent.can_redo(),
            "an invalid command discards no branch"
        );
    }

    /// Rule 6 — history survives across calls: two moves and two undo calls return
    /// the serialized diagram to the opened text.
    #[test]
    fn history_survives_across_calls_on_one_object() {
        let opened = open_description(
            r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
                "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                "stroke": "light" } ] }"#,
        )
        .expect("the opened drawing is valid");
        let opened_text = serialize_session(&opened).expect("the opened drawing serializes");

        let (once, _) = perform_command(
            &opened,
            EditingCommand::Move {
                id: id(1),
                by: delta(1, 0),
            },
        )
        .expect("the first move is valid");
        let (twice, _) = perform_command(
            &once,
            EditingCommand::Move {
                id: id(1),
                by: delta(1, 0),
            },
        )
        .expect("the second move is valid");

        let (back_one, _) = undo_session(&twice);
        let (back_two, _) = undo_session(&back_one);

        assert_eq!(
            serialize_session(&back_two).expect("the fully undone session serializes"),
            opened_text
        );
        assert!(!back_two.can_undo() && back_two.can_redo());
    }

    /// Rule 7 — rendering the session answers the example's text and an owners grid
    /// aligned with it: the shared column belongs to the front-most box, and the
    /// margin answers null.
    #[test]
    fn render_answers_who_decided_each_cell_of_the_window() {
        let session = open_description(
            r#"{ "next_id": 3, "shapes": [
                { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 },
                  "size": { "width": 3, "height": 2 }, "stroke": "light" },
                { "kind": "box", "id": 2, "at": { "x": 2, "y": 0 },
                  "size": { "width": 3, "height": 2 }, "stroke": "double" } ] }"#,
        )
        .expect("the example drawing opens");
        let window: WindowRect =
            serde_json::from_str(r#"{ "x": -1, "y": -1, "width": 6, "height": 3 }"#)
                .expect("the example window parses");

        let picture = render_session(&session, window).expect("the session renders");

        assert_eq!(picture.text, "      \n ┌─╦═╗\n └─╩═╝\n");
        assert_eq!(picture.owners.len(), 3);
        assert_eq!(picture.owners[0], vec![None, None, None, None, None, None]);
        assert_eq!(
            picture.owners[1],
            vec![None, Some(1), Some(1), Some(2), Some(2), Some(2)]
        );
        assert_eq!(
            picture.owners[2],
            vec![None, Some(1), Some(1), Some(2), Some(2), Some(2)]
        );
    }

    /// Rule 7 — the `serde_json` form of the wire picture spells an absent owner as
    /// JSON null. This proves the DTO's shape only: `serde_json` answers null for
    /// `None` by construction, so the JavaScript half of the promise is held by the
    /// runtime assertions in `example.ts`, which execute the exported functions
    /// against the packaged module (#464).
    #[test]
    fn an_untouched_cell_answers_null_not_undefined() {
        let picture = RenderedPicture {
            text: " ".to_owned(),
            owners: vec![vec![None, Some(3)]],
        };

        let value = serde_json::to_value(&picture).expect("the picture serializes");

        assert_eq!(value["owners"][0][0], serde_json::Value::Null);
        assert_eq!(value["owners"][0][1], serde_json::Value::from(3));
    }

    /// Rule 1 — an empty diagram answers no footprint on both surfaces, the DTO forms
    /// its bounds as `min` and `max`, and `None` serializes as JSON null.
    #[test]
    fn an_empty_diagram_answers_no_footprint_on_either_surface() {
        let empty = r#"{ "next_id": 1, "shapes": [] }"#;
        assert_eq!(footprint_session(&object_session(empty)), None);
        assert_eq!(
            footprint_json(empty).expect("the empty description reads"),
            None
        );

        let boxed = r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
            "at": { "x": 2, "y": 1 }, "size": { "width": 4, "height": 3 },
            "stroke": "light" } ] }"#;
        let footprint = footprint_json(boxed).expect("the boxed description reads");
        assert_eq!(
            serde_json::to_value(footprint).expect("the DTO serializes"),
            serde_json::json!({
                "min": { "x": 2, "y": 1 },
                "max": { "x": 5, "y": 3 }
            })
        );
        assert_eq!(
            serde_json::to_value(Option::<FootprintDescription>::None)
                .expect("the absent footprint serializes"),
            serde_json::Value::Null,
            "an absent footprint serializes as JSON null"
        );
    }

    /// Rules 2 and 3 — a box, a horizontal line and a vertical line each answer
    /// their exact stamped extent.
    #[test]
    fn a_box_a_horizontal_line_and_a_vertical_line_answer_their_exact_extents() {
        let cases = [
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
                    "at": { "x": 2, "y": 1 }, "size": { "width": 4, "height": 3 },
                    "stroke": "light" } ] }"#,
                footprint((2, 1), (5, 3)),
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "line", "id": 1,
                    "at": { "x": 3, "y": 4 }, "len": 5, "orientation": "horizontal",
                    "stroke": "light" } ] }"#,
                footprint((3, 4), (7, 4)),
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "line", "id": 1,
                    "at": { "x": -2, "y": 5 }, "len": 4, "orientation": "vertical",
                    "stroke": "light" } ] }"#,
                footprint((-2, 5), (-2, 8)),
            ),
        ];

        for (description, expected) in cases {
            let session = object_session(description);
            assert_eq!(footprint_session(&session), Some(expected), "{description}");
        }
    }

    /// Rule 4 — shapes at negative coordinates answer a negative minimum rather
    /// than being clamped at the origin.
    #[test]
    fn shapes_at_negative_coordinates_answer_a_negative_minimum() {
        let description = r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
            "at": { "x": -4, "y": -3 }, "size": { "width": 4, "height": 3 },
            "stroke": "light" } ] }"#;

        let session = object_session(description);
        assert_eq!(
            footprint_session(&session),
            Some(footprint((-4, -3), (-1, -1)))
        );
    }

    /// Rule 5 — a connector routed around an obstacle answers a footprint that
    /// includes detour cells lying outside every declared shape's extent. The
    /// declared shapes span x 0..=6 and y 0..=0; the route's first step from its
    /// `from` endpoint leaving left is the detour cell `(-1, 0)`.
    #[test]
    fn a_connector_routed_around_an_obstacle_answers_a_footprint_that_includes_the_detour() {
        let actual = footprint_json(ROUTED).expect("the routed fixture reads");

        let detour = Pos { x: -1, y: 0 };
        assert!(
            detour.x < 0,
            "the detour cell (-1, 0) lies outside the declared x extent 0..=6"
        );
        let bounds = actual.expect("the routed connector stamps cells");
        assert!(
            bounds.min.x <= detour.x
                && bounds.min.y <= detour.y
                && bounds.max.x >= detour.x
                && bounds.max.y >= detour.y,
            "the footprint excludes the detour cell (-1, 0): {bounds:?}"
        );
        assert_eq!(actual, Some(footprint((-1, -1), (7, 0))));
    }

    /// Rule 6 — repeated calls on an unchanged session answer equally, and a
    /// figure behind a filled box still contributes to the footprint: the back
    /// box reaches `(-2, -1)` and the front box alone would answer
    /// `(0, 0)-(5, 3)`, so the measured bounds differ with and without it.
    #[test]
    fn repeated_footprint_calls_answer_equally_and_a_figure_behind_a_filled_box_still_counts() {
        let behind = r#"{ "next_id": 3, "shapes": [
            { "kind": "box", "id": 1, "at": { "x": -2, "y": -1 },
              "size": { "width": 4, "height": 2 }, "stroke": "light", "fill": "░" },
            { "kind": "box", "id": 2, "at": { "x": 0, "y": 0 },
              "size": { "width": 6, "height": 4 }, "stroke": "light", "fill": "▓" } ] }"#;
        let session = object_session(behind);

        let first = footprint_session(&session);
        assert_eq!(first, Some(footprint((-2, -1), (5, 3))));
        assert_eq!(
            footprint_session(&session),
            first,
            "a repeated call on an unchanged session answers equally"
        );
        assert_eq!(
            footprint_json(behind).expect("the behind-box fixture reads"),
            first,
            "the figure behind the filled box was measured beside the box in front of it"
        );
    }

    /// Rule 7 — a session footprint answers the diagram that stands now: after
    /// `add`, `perform` (move), `undo` and `redo`, the next call measures the
    /// changed diagram. Nothing is cached across calls.
    #[test]
    fn a_session_footprint_follows_add_move_undo_and_redo() {
        let empty = object_session(r#"{ "next_id": 1, "shapes": [] }"#);
        assert_eq!(footprint_session(&empty), None);

        let (added, assigned) = add_shape(&empty, box_at(0));
        assert_eq!(assigned, id(1));
        let added_footprint = Some(footprint((0, 0), (2, 1)));
        assert_eq!(footprint_session(&added), added_footprint);

        let (moved, affected) = perform_command(
            &added,
            EditingCommand::Move {
                id: id(1),
                by: delta(2, 3),
            },
        )
        .expect("the move is valid");
        assert_eq!(affected, Some(Affected::One(id(1))));
        let moved_footprint = Some(footprint((2, 3), (4, 4)));
        assert_eq!(footprint_session(&moved), moved_footprint);

        let (undone, _) = undo_session(&moved);
        assert_eq!(footprint_session(&undone), added_footprint);

        let (redone, _) = redo_session(&undone);
        assert_eq!(footprint_session(&redone), moved_footprint);
    }

    /// Rule 8 — both surfaces agree: for a valid description, the stateless
    /// footprint equals the footprint of a session opened from it.
    #[test]
    fn footprint_description_and_a_session_opened_from_it_answer_the_same_footprint() {
        for fixture in [DRAWING, ROUTED] {
            let session = object_session(fixture);
            let description: Description =
                serde_json::from_str(fixture).expect("valid description DTO");
            let stateless = footprint_description(description);
            let session_footprint = footprint_session(&session);
            assert!(
                stateless.is_some() && session_footprint.is_some(),
                "both surfaces must answer a real footprint on {fixture}: \
                 {stateless:?} vs {session_footprint:?}"
            );
            assert_eq!(
                stateless, session_footprint,
                "the two surfaces disagree on {fixture}"
            );
        }
    }

    /// Rule 9 — coordinates are never clamped or truncated to a window size: a
    /// 65536-cell span on both axes is answered untouched.
    #[test]
    fn a_footprint_wider_than_any_window_is_not_clamped() {
        let description = r#"{ "next_id": 3, "shapes": [
            { "kind": "line", "id": 1, "at": { "x": -32768, "y": -32768 },
              "len": 1, "orientation": "horizontal", "stroke": "light" },
            { "kind": "line", "id": 2, "at": { "x": 32767, "y": 32767 },
              "len": 1, "orientation": "horizontal", "stroke": "light" } ] }"#;

        let actual = footprint_json(description)
            .expect("the wide fixture reads")
            .expect("the wide fixture stamps cells");
        assert_eq!(actual, footprint((-32768, -32768), (32767, 32767)));
        assert_eq!(
            i32::from(actual.max.x) - i32::from(actual.min.x) + 1,
            65_536,
            "the x span reaches 65536 cells"
        );
        assert_eq!(
            i32::from(actual.max.y) - i32::from(actual.min.y) + 1,
            65_536,
            "the y span reaches 65536 cells"
        );
    }

    /// Rule 10 — a malformed description passed to the stateless footprint
    /// helper is refused naming the field, as `renderDescription` refuses it.
    #[test]
    fn a_malformed_description_is_refused_by_footprint_description_naming_the_field() {
        let cases: &[(&str, &str)] = &[
            ("{}", "`next_id`"),
            (r#"{ "next_id": 1 }"#, "`shapes`"),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "box",
                    "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                    "stroke": "light" } ] }"#,
                "`id`",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "triangle", "id": 1 } ] }"#,
                "triangle",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 0,
                    "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                    "stroke": "light" } ] }"#,
                "`id` is an ordinal",
            ),
            (
                r#"{ "next_id": 70000, "shapes": [] }"#,
                "`next_id` is an ordinal",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
                    "at": { "x": 40000, "y": 0 }, "size": { "width": 4, "height": 3 },
                    "stroke": "light" } ] }"#,
                "`x`",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
                    "at": { "x": 0, "y": 0 }, "size": { "width": 70000, "height": 3 },
                    "stroke": "light" } ] }"#,
                "`width`",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
                    "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                    "stroke": "light", "fill": "ab" } ] }"#,
                "`fill`",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "box", "id": 1,
                    "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                    "stroke": "light", "text": "a\tb" } ] }"#,
                "`text`",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "line", "id": 1,
                    "at": { "x": 0, "y": 0 }, "len": 3, "orientation": "diagonal",
                    "stroke": "light" } ] }"#,
                "diagonal",
            ),
            (
                r#"{ "next_id": 2, "shapes": [ { "kind": "connector", "id": 1,
                    "from": { "at": { "kind": "point", "x": 0, "y": 0 },
                              "terminal": { "kind": "arm" } },
                    "to": { "at": { "kind": "point", "x": 6, "y": 0 }, "leaving": "left",
                            "terminal": { "kind": "arm" } },
                    "stroke": "light" } ] }"#,
                "missing field `leaving`",
            ),
        ];

        for (description, needle) in cases {
            match footprint_json(description) {
                Ok(_) => panic!("a malformed description must be refused: {description}"),
                Err(error) => assert!(
                    error.contains(needle),
                    "the refusal {error:?} must carry {needle:?}"
                ),
            }
        }
    }

    /// D3 — every arm of the wire `Command` maps to exactly one editing command, with
    /// its ids, displacements, endpoint and anchor spellings carried through.
    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the mapping test covers every wire command arm in one place"
    )]
    fn every_command_kind_maps_to_its_command() {
        let wire = r#"[
            { "kind": "move", "id": 1, "by": { "dx": 1, "dy": -2 } },
            { "kind": "resize", "id": 2, "by": { "dx": 3, "dy": 4 } },
            { "kind": "rotateLine", "id": 3 },
            { "kind": "setStroke", "id": 4, "stroke": "double" },
            { "kind": "setText", "id": 5, "text": "Hi" },
            { "kind": "invertTerminals", "id": 6 },
            { "kind": "moveEndpoint", "id": 7, "end": "from",
              "by": { "dx": 1, "dy": -2 }, "out": 3 },
            { "kind": "resetEndpoint", "id": 8, "end": "to" },
            { "kind": "setEndpointTerminal", "id": 9, "end": "from",
              "terminal": { "kind": "symbol", "style": "solid" } },
            { "kind": "detachEndpoint", "id": 10, "end": "to" },
            { "kind": "setEndpointLeaving", "id": 11, "end": "from", "leaving": "left" },
            { "kind": "hang", "id": 12, "end": "to", "target": 2, "anchor": "bottom" },
            { "kind": "forward", "id": 13 },
            { "kind": "backward", "id": 14 },
            { "kind": "toFront", "id": 15 },
            { "kind": "toBack", "id": 16 },
            { "kind": "add", "shape": { "kind": "box", "at": { "x": 0, "y": 0 },
              "size": { "width": 3, "height": 2 }, "stroke": "light" } },
            { "kind": "remove", "id": 17 },
            { "kind": "clear" },
            { "kind": "import", "diagram": { "next_id": 2, "shapes": [
              { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 },
                "size": { "width": 3, "height": 2 }, "stroke": "light" }
            ] } },
            { "kind": "setEndpointPoint", "id": 18, "end": "from",
              "at": { "x": 5, "y": 6 }, "leaving": "up" },
            { "kind": "batch", "commands": [
              { "kind": "move", "id": 19, "by": { "dx": 0, "dy": 1 } },
              { "kind": "setEndpointPoint", "id": 20, "end": "to",
                "at": { "x": -2, "y": 3 } }
            ] }
        ]"#;
        let commands: Vec<CommandInput> =
            serde_json::from_str(wire).expect("every arm is well formed");

        let mapped: Vec<EditingCommand> = commands.into_iter().map(Into::into).collect();

        let expected_import = monospace_diagram::Diagram::numbered_from(
            std::num::NonZeroU16::new(2).expect("nonzero"),
        )
        .add_under(
            id(1),
            DiagramShape::Box {
                at: Pos { x: 0, y: 0 },
                size: Size {
                    width: 3,
                    height: 2,
                },
                stroke: light(),
                fill: None,
                text: None,
            },
        );
        let expected = vec![
            EditingCommand::Move {
                id: id(1),
                by: delta(1, -2),
            },
            EditingCommand::Resize {
                id: id(2),
                by: delta(3, 4),
            },
            EditingCommand::RotateLine { id: id(3) },
            EditingCommand::SetStroke {
                id: id(4),
                stroke: Stroke::from("double"),
            },
            EditingCommand::SetText {
                id: id(5),
                text: Some(Text::new("Hi").expect("one line of glyphs")),
            },
            EditingCommand::InvertTerminals { id: id(6) },
            EditingCommand::MoveEndpoint {
                id: id(7),
                end: End::From,
                by: delta(1, -2),
                out: 3,
            },
            EditingCommand::ResetEndpoint {
                id: id(8),
                end: End::To,
            },
            EditingCommand::SetEndpointTerminal {
                id: id(9),
                end: End::From,
                terminal: CoreTerminal::Symbol {
                    style: monospace_core::SymbolStyleName::from("solid"),
                },
            },
            EditingCommand::DetachEndpoint {
                id: id(10),
                end: End::To,
            },
            EditingCommand::SetEndpointLeaving {
                id: id(11),
                end: End::From,
                leaving: Direction::Left,
            },
            EditingCommand::Hang {
                id: id(12),
                end: End::To,
                target: id(2),
                anchor: Anchor::Bottom,
            },
            EditingCommand::Forward { id: id(13) },
            EditingCommand::Backward { id: id(14) },
            EditingCommand::ToFront { id: id(15) },
            EditingCommand::ToBack { id: id(16) },
            EditingCommand::Add {
                shape: DiagramShape::Box {
                    at: Pos { x: 0, y: 0 },
                    size: Size {
                        width: 3,
                        height: 2,
                    },
                    stroke: light(),
                    fill: None,
                    text: None,
                },
            },
            EditingCommand::Remove { id: id(17) },
            EditingCommand::Clear,
            EditingCommand::Import {
                diagram: expected_import,
            },
            EditingCommand::SetEndpointPoint {
                id: id(18),
                end: End::From,
                at: Pos { x: 5, y: 6 },
                leaving: Some(Direction::Up),
            },
            EditingCommand::Batch {
                commands: vec![
                    EditingCommand::Move {
                        id: id(19),
                        by: delta(0, 1),
                    },
                    EditingCommand::SetEndpointPoint {
                        id: id(20),
                        end: End::To,
                        at: Pos { x: -2, y: 3 },
                        leaving: None,
                    },
                ],
            },
        ];
        assert_eq!(mapped.len(), expected.len(), "one case per editing command");
        for (index, (left, right)) in mapped.iter().zip(expected.iter()).enumerate() {
            assert!(
                same_editing_command(left, right),
                "mismatch at editing command case {index}"
            );
        }
        assert_eq!(mapped.len(), 22, "one case per editing command");
    }

    /// Rules 2, 7 and 9 of #478: clearing a diagram with a connector hanging from a box
    /// records `Whole`, restores canonical JSON byte-for-byte on undo, and reopening the
    /// cleared description continues numbering from the preserved counter.
    #[test]
    fn clear_records_whole_restores_canonical_description_and_preserves_counter() {
        let initial = r#"{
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
        }"#;
        let session = object_session(initial);
        let saved = serialize_session(&session).expect("canonical before clear");

        let (cleared, affected) =
            perform_command(&session, EditingCommand::Clear).expect("clear succeeds");
        assert_eq!(affected, Some(Affected::Whole));
        let cleared_text = serialize_session(&cleared).expect("cleared serializes");
        assert_eq!(cleared_text, "{\n  \"next_id\": 3,\n  \"shapes\": []\n}\n");

        let (undone, undo_affected) = undo_session(&cleared);
        assert_eq!(undo_affected, Some(Affected::Whole));
        assert_eq!(
            serialize_session(&undone).expect("undone serializes"),
            saved
        );

        let (redone, redo_affected) = super::redo_session(&undone);
        assert_eq!(redo_affected, Some(Affected::Whole));
        assert_eq!(
            serialize_session(&redone).expect("redone serializes"),
            cleared_text
        );

        let reopened = open_description(&cleared_text).expect("cleared description reopens");
        let (_, assigned) = add_shape(&reopened, box_at(0));
        assert_eq!(assigned, id(3));
    }

    /// Rules 3, 4 and 7 of #478: clearing an already empty diagram answers `None` and leaves
    /// `can_undo` / `can_redo` untouched, while a changing clear from behind the end discards redo.
    #[test]
    fn clear_of_empty_diagram_is_a_no_op_and_clear_of_nonempty_discards_redo() {
        let empty = object_session(r#"{ "next_id": 3, "shapes": [] }"#);
        let (after_noop, affected) =
            perform_command(&empty, EditingCommand::Clear).expect("empty clear succeeds");
        assert_eq!(affected, None);
        assert!(!after_noop.can_undo());
        assert!(!after_noop.can_redo());

        let populated = object_session(
            r#"{ "next_id": 2, "shapes": [{ "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 }, "stroke": "light" }] }"#,
        );
        let (moved, _) = perform_command(
            &populated,
            EditingCommand::Move {
                id: id(1),
                by: delta(2, 0),
            },
        )
        .expect("move succeeds");
        let (undone, _) = undo_session(&moved);
        assert!(undone.can_redo());

        let (cleared, affected) =
            perform_command(&undone, EditingCommand::Clear).expect("clear succeeds");
        assert_eq!(affected, Some(Affected::Whole));
        assert!(!cleared.can_redo());
        assert!(cleared.can_undo());
    }

    /// Rules 2–7 of #478: the boundary table starting with box 1 under `next_id: 1`.
    #[test]
    fn clear_add_walk_table_answers_exact_scopes_and_counters() {
        let initial = r#"{
            "next_id": 1,
            "shapes": [
                { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 }, "stroke": "light" }
            ]
        }"#;
        let line = DiagramShape::Line {
            at: Pos { x: 0, y: 0 },
            len: 5,
            orientation: monospace_core::Orientation::Vertical,
            stroke: light(),
        };

        let s0 = object_session(initial);
        let (s1, a1) = perform_command(&s0, EditingCommand::Clear).expect("clear");
        assert_eq!(a1, Some(Affected::Whole));
        assert_eq!(s1.diagram().shape_count(), 0);
        assert_eq!(s1.diagram().next_id().get(), 1);

        let (s2, added_id) = add_shape(&s1, line);
        assert_eq!(added_id, id(1));
        assert_eq!(s2.diagram().next_id().get(), 2);

        let (s3, a3) = undo_session(&s2);
        assert_eq!(a3, Some(Affected::One(id(1))));
        assert_eq!(s3.diagram().shape_count(), 0);
        assert_eq!(s3.diagram().next_id().get(), 1);

        let (s4, a4) = perform_command(&s3, EditingCommand::Clear).expect("no-op clear");
        assert_eq!(a4, None);
        assert!(s4.can_undo());
        assert!(s4.can_redo());

        let (s5, a5) = undo_session(&s4);
        assert_eq!(a5, Some(Affected::Whole));
        assert_eq!(s5.diagram().shape_count(), 1);
        assert_eq!(s5.diagram().next_id().get(), 1);

        let (s6, a6) = super::redo_session(&s5);
        assert_eq!(a6, Some(Affected::Whole));
        assert_eq!(s6.diagram().shape_count(), 0);
        assert_eq!(s6.diagram().next_id().get(), 1);

        let (s7, a7) = super::redo_session(&s6);
        assert_eq!(a7, Some(Affected::One(id(1))));
        assert_eq!(s7.diagram().shape_count(), 1);
        assert_eq!(s7.diagram().next_id().get(), 2);
    }

    /// Rules 5–8 and 10 of #473: importing through the wire DTO merges retained figures,
    /// answers `Whole`, derives the appended tail, restores on undo/redo, and resolves repeated
    /// source identities before rule 3 omission.
    #[test]
    fn import_merges_retained_figures_answers_whole_and_derives_appended_tail() {
        let dest = object_session(
            r#"{
                "next_id": 3,
                "shapes": [
                    { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 8, "height": 3 }, "stroke": "light", "text": "Client" },
                    { "kind": "box", "id": 2, "at": { "x": 10, "y": 0 }, "size": { "width": 8, "height": 3 }, "stroke": "light", "text": "Server" }
                ]
            }"#,
        );
        let before_count = describe_session(&dest).shapes.len();
        let before_json = serialize_session(&dest).expect("before serializes");

        let import_cmd: CommandInput = serde_json::from_str(
            r#"{
                "kind": "import",
                "diagram": {
                    "next_id": 9,
                    "shapes": [
                        { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 9, "height": 3 }, "stroke": "light", "text": "Database" },
                        {
                            "kind": "connector", "id": 2,
                            "from": { "at": { "kind": "reference", "shape": 7, "anchor": "right" }, "terminal": { "kind": "arm" } },
                            "to": { "at": { "kind": "point", "x": 20, "y": 1 }, "leaving": "right", "terminal": { "kind": "arm" } },
                            "stroke": "light"
                        },
                        { "kind": "box", "id": 3, "at": { "x": 12, "y": 0 }, "size": { "width": 7, "height": 3 }, "stroke": "light", "text": "Cache" },
                        {
                            "kind": "connector", "id": 4,
                            "from": { "at": { "kind": "reference", "shape": 1, "anchor": "right" }, "terminal": { "kind": "arm" } },
                            "to": { "at": { "kind": "reference", "shape": 3, "anchor": "left" }, "terminal": { "kind": "arm" } },
                            "stroke": "light"
                        }
                    ]
                }
            }"#,
        )
        .expect("import wire command parses");

        let (imported, affected) =
            perform_command(&dest, import_cmd.into()).expect("import succeeds");
        assert_eq!(affected, Some(Affected::Whole));

        let described = describe_session(&imported);
        assert_eq!(described.next_id.get(), 6);
        let tail_ids: Vec<u16> = described.shapes[before_count..]
            .iter()
            .map(|shape| shape.id.get())
            .collect();
        assert_eq!(tail_ids, vec![3, 4, 5]);

        let after_json = serialize_session(&imported).expect("after serializes");
        let (undone, undo_affected) = undo_session(&imported);
        assert_eq!(undo_affected, Some(Affected::Whole));
        assert_eq!(
            serialize_session(&undone).expect("undone serializes"),
            before_json
        );
        let (redone, redo_affected) = super::redo_session(&undone);
        assert_eq!(redo_affected, Some(Affected::Whole));
        assert_eq!(
            serialize_session(&redone).expect("redone serializes"),
            after_json
        );

        // Rule 8: repeated source id whose last entry replaces a broken connector survives rule 3.
        let repeated_cmd: CommandInput = serde_json::from_str(
            r#"{
                "kind": "import",
                "diagram": {
                    "next_id": 3,
                    "shapes": [
                        {
                            "kind": "connector", "id": 1,
                            "from": { "at": { "kind": "reference", "shape": 99, "anchor": "right" }, "terminal": { "kind": "arm" } },
                            "to": { "at": { "kind": "point", "x": 8, "y": 1 }, "leaving": "right", "terminal": { "kind": "arm" } },
                            "stroke": "light"
                        },
                        { "kind": "box", "id": 2, "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 }, "stroke": "light" },
                        {
                            "kind": "connector", "id": 1,
                            "from": { "at": { "kind": "reference", "shape": 2, "anchor": "right" }, "terminal": { "kind": "arm" } },
                            "to": { "at": { "kind": "point", "x": 8, "y": 1 }, "leaving": "right", "terminal": { "kind": "arm" } },
                            "stroke": "light"
                        }
                    ]
                }
            }"#,
        )
        .expect("repeated-id import command parses");
        let empty = object_session(r#"{ "next_id": 1, "shapes": [] }"#);
        let (after_repeated, repeated_affected) =
            perform_command(&empty, repeated_cmd.into()).expect("repeated import succeeds");
        assert_eq!(repeated_affected, Some(Affected::Whole));
        assert_eq!(describe_session(&after_repeated).shapes.len(), 2);
    }

    /// Rules 5 and 10 of #473: empty and all-omitted imports answer `None` even immediately
    /// after a `Whole` step and leave pending redo intact.
    #[test]
    fn empty_or_all_omitted_import_answers_null_and_preserves_redo_even_after_whole() {
        let initial = object_session(
            r#"{ "next_id": 2, "shapes": [{ "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 }, "stroke": "light" }] }"#,
        );
        let (cleared, _) = perform_command(&initial, EditingCommand::Clear).expect("clear");
        let (added, _) = add_shape(&cleared, box_at(0));
        let (at_empty_after_clear, _) = undo_session(&added);
        assert_eq!(
            at_empty_after_clear.affected_by_undo(),
            Some(Affected::Whole)
        );
        assert!(at_empty_after_clear.can_redo());

        for wire in [
            r#"{ "kind": "import", "diagram": { "next_id": 2, "shapes": [] } }"#,
            r#"{
                "kind": "import",
                "diagram": {
                    "next_id": 3,
                    "shapes": [{
                        "kind": "connector", "id": 2,
                        "from": { "at": { "kind": "reference", "shape": 7, "anchor": "right" }, "terminal": { "kind": "arm" } },
                        "to": { "at": { "kind": "point", "x": 20, "y": 1 }, "leaving": "right", "terminal": { "kind": "arm" } },
                        "stroke": "light"
                    }]
                }
            }"#,
        ] {
            let cmd: CommandInput = serde_json::from_str(wire).expect("valid no-op import");
            let (after, affected) =
                perform_command(&at_empty_after_clear, cmd.into()).expect("perform succeeds");
            assert_eq!(affected, None);
            assert!(after.can_redo());
            let (redone, _) = super::redo_session(&after);
            assert_eq!(
                serialize_session(&redone).expect("redone"),
                serialize_session(&added).expect("added")
            );
        }
    }

    /// Rule 10 of #473: non-object, array (including 2-element sequence), null, and zero
    /// `next_id` import payloads are rejected naming the offending field before any edit.
    #[test]
    fn malformed_import_diagram_is_refused_naming_field() {
        for (wire, expected_field) in [
            (
                r#"{ "kind": "import", "diagram": "{\"next_id\":1,\"shapes\":[]}" }"#,
                "`diagram`",
            ),
            (r#"{ "kind": "import", "diagram": [] }"#, "`diagram`"),
            (r#"{ "kind": "import", "diagram": [1, []] }"#, "`diagram`"),
            (r#"{ "kind": "import", "diagram": null }"#, "`diagram`"),
            (
                r#"{ "kind": "import", "diagram": { "next_id": 0, "shapes": [] } }"#,
                "`next_id`",
            ),
        ] {
            let error =
                serde_json::from_str::<CommandInput>(wire).expect_err("malformed import must fail");
            let message = error.to_string();
            assert!(
                message.contains(expected_field),
                "error for {wire} did not name {expected_field}: {message}"
            );
        }
    }

    /// 07 §5.3 — the resolved geometry spells the description's own enums, camel cases
    /// `terminalCell` and `anchorCell`, spells a free point's missing anchor cell as
    /// `null`, and keeps the four anchors in `[top, right, bottom, left]` order.
    #[test]
    fn geometry_description_spells_bounds_anchors_and_connector_endpoints() {
        use serde_json::json;

        let description: Description = serde_json::from_str(
            r#"{
                "next_id": 5,
                "shapes": [
                    { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 },
                      "size": { "width": 4, "height": 3 }, "stroke": "light" },
                    { "kind": "line", "id": 2, "at": { "x": 6, "y": 0 }, "len": 3,
                      "orientation": "vertical", "stroke": "light" },
                    { "kind": "connector", "id": 3,
                      "from": { "at": { "kind": "reference", "shape": 1, "anchor": "right",
                                        "offset": { "dx": 1, "dy": 0 }, "out": 1 },
                                "terminal": { "kind": "arm" } },
                      "to": { "at": { "kind": "point", "x": 9, "y": 2 }, "leaving": "left",
                              "terminal": { "kind": "arm" } },
                      "stroke": "light" },
                    { "kind": "connector", "id": 4,
                      "from": { "at": { "kind": "reference", "shape": 99, "anchor": "top" },
                                "terminal": { "kind": "arm" } },
                      "to": { "at": { "kind": "point", "x": 0, "y": 5 }, "leaving": "up",
                              "terminal": { "kind": "arm" } },
                      "stroke": "light" }
                ]
            }"#,
        )
        .expect("the geometry fixture parses");
        let geometry = geometry_description(description);
        let value = serde_json::to_value(&geometry).expect("the geometry serializes");

        assert_eq!(value[0]["kind"], "box");
        assert_eq!(value[0]["id"], 1);
        assert_eq!(
            value[0]["bounds"],
            json!({ "x": 0, "y": 0, "width": 4, "height": 3 })
        );
        let anchors = value[0]["anchors"].as_array().expect("four anchors");
        assert_eq!(anchors.len(), 4);
        let names: Vec<&str> = anchors
            .iter()
            .filter_map(|anchor| anchor["anchor"].as_str())
            .collect();
        assert_eq!(names, vec!["top", "right", "bottom", "left"]);
        assert_eq!(
            anchors[1],
            json!({ "anchor": "right", "cell": { "x": 3, "y": 1 }, "leaving": "right" })
        );

        assert_eq!(value[1]["kind"], "line");
        assert_eq!(value[1]["orientation"], "vertical");
        assert_eq!(
            value[1]["bounds"],
            json!({ "x": 6, "y": 0, "width": 1, "height": 3 })
        );
        assert_eq!(
            value[1]["anchors"][0],
            json!({ "anchor": "top", "cell": { "x": 6, "y": 0 }, "leaving": "up" })
        );

        assert_eq!(value[2]["kind"], "connector");
        assert_eq!(
            value[2]["from"],
            json!({
                "terminalCell": { "x": 5, "y": 1 },
                "anchorCell": { "x": 3, "y": 1 },
                "leaving": "right"
            })
        );
        assert_eq!(
            value[2]["to"],
            json!({
                "terminalCell": { "x": 9, "y": 2 },
                "anchorCell": null,
                "leaving": "left"
            })
        );
        assert_eq!(value[3]["from"], serde_json::Value::Null);
        assert_eq!(
            value[3]["to"],
            json!({
                "terminalCell": { "x": 0, "y": 5 },
                "anchorCell": null,
                "leaving": "up"
            })
        );

        let session = object_session(
            r#"{ "next_id": 2, "shapes": [{ "kind": "box", "id": 1,
                "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                "stroke": "light" }] }"#,
        );
        let session_geometry: Vec<ShapeGeometryOutput> = geometry_of(session.diagram());
        let session_value =
            serde_json::to_value(&session_geometry).expect("the session geometry serializes");
        assert_eq!(session_value[0]["kind"], "box");
        assert_eq!(session_value[0]["bounds"]["width"], 4);
    }

    /// 07 §4.1 and §4.3 — `perform` spells applied, noop and invalid as a tagged union,
    /// reports `affected` as a number or `"whole"`, and leaves the session untouched on
    /// noop and invalid.
    #[test]
    fn perform_result_spells_applied_noop_and_invalid() {
        use serde_json::json;

        let session = object_session(
            r#"{ "next_id": 2, "shapes": [{ "kind": "box", "id": 1,
                "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                "stroke": "light" }] }"#,
        );
        let command = |wire: &str| -> EditingCommand {
            serde_json::from_str::<CommandInput>(wire)
                .expect("the wire command parses")
                .into()
        };
        let result = |outcome: monospace_editing::PerformOutcome| {
            let (next, output) = super::perform_result(outcome);
            (
                next,
                serde_json::to_value(&output).expect("the result serializes"),
            )
        };

        let applied = command(
            r#"{ "kind": "batch", "commands": [
                { "kind": "move", "id": 1, "by": { "dx": 1, "dy": 0 } },
                { "kind": "resize", "id": 1, "by": { "dx": 1, "dy": 1 } }
            ] }"#,
        );
        let (next, value) = result(session.try_perform(applied));
        assert_eq!(value, json!({ "kind": "applied", "affected": 1 }));
        assert!(next.expect("applied leaves a session").can_undo());

        let clear = command(r#"{ "kind": "clear" }"#);
        let (next, value) = result(session.try_perform(clear));
        assert_eq!(value, json!({ "kind": "applied", "affected": "whole" }));
        assert!(next.is_some());

        let noop = command(r#"{ "kind": "move", "id": 1, "by": { "dx": 0, "dy": 0 } }"#);
        let (next, value) = result(session.try_perform(noop));
        assert_eq!(value, json!({ "kind": "noop" }));
        assert!(next.is_none());

        let invalid = command(r#"{ "kind": "move", "id": 99, "by": { "dx": 1, "dy": 0 } }"#);
        let (next, value) = result(session.try_perform(invalid));
        assert_eq!(
            value,
            json!({ "kind": "invalid", "reason": "shape 99 not found" })
        );
        assert!(next.is_none());
    }

    /// 07 §3.2 and §4.2 — `preview` answers the picture and geometry of the diagram the
    /// command would leave, without changing the session or its history.
    #[test]
    fn preview_result_carries_picture_and_geometry_without_changing_session() {
        use serde_json::json;

        let session = object_session(
            r#"{ "next_id": 2, "shapes": [{ "kind": "box", "id": 1,
                "at": { "x": 0, "y": 0 }, "size": { "width": 2, "height": 2 },
                "stroke": "light" }] }"#,
        );
        let before = serialize_session(&session).expect("the session serializes");
        let window: WindowRect =
            serde_json::from_str(r#"{ "x": 0, "y": 0, "width": 4, "height": 2 }"#)
                .expect("the window parses");
        let command: EditingCommand = serde_json::from_str::<CommandInput>(
            r#"{ "kind": "move", "id": 1, "by": { "dx": 1, "dy": 0 } }"#,
        )
        .expect("the wire command parses")
        .into();

        let outcome = session.preview(&command);
        let output = super::preview_result(outcome, window.window().expect("the window holds"));
        let value = serde_json::to_value(&output).expect("the preview serializes");
        assert_eq!(value["kind"], "applied");
        assert_eq!(value["affected"], 1);
        assert_eq!(value["geometry"][0]["bounds"]["x"], 1);
        assert_eq!(value["picture"]["owners"][0][0], serde_json::Value::Null);
        assert_eq!(value["picture"]["owners"][0][1], 1);
        assert_eq!(
            serialize_session(&session).expect("the session still serializes"),
            before
        );
        assert!(!session.can_undo() && !session.can_redo());

        let clear: EditingCommand = serde_json::from_str::<CommandInput>(r#"{ "kind": "clear" }"#)
            .expect("clear parses")
            .into();
        let outcome = session.preview(&clear);
        let output = super::preview_result(outcome, window.window().expect("the window holds"));
        let value = serde_json::to_value(&output).expect("the applied clear preview serializes");
        assert_eq!(value["kind"], "applied");
        assert_eq!(value["affected"], "whole");

        let invalid: EditingCommand = serde_json::from_str::<CommandInput>(
            r#"{ "kind": "move", "id": 99, "by": { "dx": 1, "dy": 0 } }"#,
        )
        .expect("the invalid wire command parses")
        .into();
        let outcome = session.preview(&invalid);
        let output = super::preview_result(outcome, window.window().expect("the window holds"));
        let value = serde_json::to_value(&output).expect("the invalid preview serializes");
        assert_eq!(
            value,
            json!({ "kind": "invalid", "reason": "shape 99 not found" })
        );
    }

    /// 07 §4.1 — a batch nine levels deep parses at the wire and the editing layer
    /// refuses it as `invalid`, while eight levels still apply.
    #[test]
    fn batch_depth_above_the_domain_limit_is_invalid_and_eight_levels_apply() {
        fn nested(depth: usize) -> String {
            let mut wire = String::from(r#"{ "kind": "clear" }"#);
            for _ in 0..depth {
                wire = format!(r#"{{ "kind": "batch", "commands": [{wire}] }}"#);
            }
            wire
        }

        let session = object_session(
            r#"{ "next_id": 2, "shapes": [{ "kind": "box", "id": 1,
                "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
                "stroke": "light" }] }"#,
        );

        let eight: CommandInput = serde_json::from_str(&nested(8)).expect("depth 8 parses");
        let (cleared, affected) = perform_command(&session, eight.into()).expect("depth 8 applies");
        assert_eq!(affected, Some(Affected::Whole));
        assert_eq!(cleared.diagram().shape_count(), 0);

        let nine: CommandInput = serde_json::from_str(&nested(9)).expect("depth 9 parses");
        let error = perform_command(&session, nine.into())
            .map(|_| ())
            .expect_err("depth 9 is invalid");
        let reason = error.to_string();
        assert!(
            reason.contains("batch nesting exceeds 8 levels"),
            "unexpected refusal: {reason}"
        );
    }
}
