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
//! `MonospaceSession` is the stateful one: `open` parses a description into
//! `monospace_editing::Session`, `perform` and `add` change it, `undo` and `redo` walk
//! its history, `serialize` writes the diagram back as description text, and `render`
//! draws a window of it. The Rust session is a value and is replaced from inside the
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

use std::{fmt, num::NonZeroU16};

use monospace_core::{
    Buffer, Direction, Glyph, Offset, Orientation as CoreOrientation, OwnerReader, Pos, Stroke,
    SymbolStyleName, Text, Window,
};
use monospace_description::{parse as parse_description, serialize as serialize_description};
use monospace_diagram::{
    Anchor, Delta, Diagram, End, Endpoint as DiagramEndpoint, Reference, Shape as DiagramShape,
    ShapeId,
};
use monospace_editing::{Command as EditingCommand, Session};
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize};
use wasm_bindgen::prelude::*;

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
    let text = String::deserialize(deserializer)?;
    Glyph::new(&text).ok_or_else(|| {
        serde::de::Error::custom(format!("{text:?} is not exactly one grapheme cluster"))
    })
}

/// Deserializes an optional glyph field (`fill`): absent stays `None`; present, it is
/// checked the same way a required one is.
fn deserialize_optional_glyph<'de, D>(deserializer: D) -> Result<Option<Glyph>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    struct Wrapper(#[serde(deserialize_with = "deserialize_glyph")] Glyph);

    Ok(Option::<Wrapper>::deserialize(deserializer)?.map(|wrapper| wrapper.0))
}

/// Deserializes a text field: one string split on newlines, any other control
/// character refused by the field's name.
fn deserialize_text<'de, D>(deserializer: D) -> Result<Text, D::Error>
where
    D: Deserializer<'de>,
{
    let content = String::deserialize(deserializer)?;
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
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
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
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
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
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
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
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Terminal {
    Glyph {
        #[serde(deserialize_with = "deserialize_glyph")]
        glyph: Glyph,
    },
    Symbol {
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
#[derive(Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
struct OffsetDescription {
    dx: i16,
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

/// What an endpoint's `at` is, tagged by `kind`: a point, or a reference to a side of
/// another figure. The tag is the rule: a file cannot say both, cannot say neither,
/// and cannot say one by mistake.
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum At {
    Point {
        x: i16,
        y: i16,
    },
    Reference {
        #[serde(deserialize_with = "shape")]
        shape: NonZeroU16,
        anchor: AnchorDescription,
        #[serde(default)]
        offset: OffsetDescription,
        #[serde(default)]
        out: i16,
    },
}

/// One endpoint of a connector: where it stands, the direction it leaves in, and its
/// terminal.
///
/// A point endpoint requires `leaving`; a reference endpoint derives its leaving
/// direction from its anchor and must not specify one. Both mistakes are refused
/// naming `leaving` rather than read as either.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Endpoint {
    at: At,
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
            #[serde(default)]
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
#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum ShapeInput {
    Box {
        at: PosDescription,
        size: SizeDescription,
        stroke: String,
        #[serde(default, deserialize_with = "deserialize_optional_glyph")]
        fill: Option<Glyph>,
        #[serde(default, deserialize_with = "deserialize_optional_text")]
        text: Option<Text>,
    },
    Line {
        at: PosDescription,
        len: u16,
        orientation: Orientation,
        stroke: String,
    },
    Connector {
        from: Endpoint,
        to: Endpoint,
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
#[derive(Deserialize, Debug, PartialEq, Eq)]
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
        }
    }
}

/// A position, mirroring the core's ranges so an out-of-range number is refused the
/// way the file format refuses it.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
struct PosDescription {
    x: i16,
    y: i16,
}

impl From<PosDescription> for Pos {
    fn from(pos: PosDescription) -> Self {
        Pos { x: pos.x, y: pos.y }
    }
}

/// A size, mirroring the core's ranges.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
struct SizeDescription {
    width: u16,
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
#[derive(Deserialize, Debug, PartialEq, Eq)]
struct Description {
    #[serde(deserialize_with = "next_id")]
    next_id: NonZeroU16,
    shapes: Vec<ShapeEntry>,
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

/// The ordinal an identity writes, read back out of its `Display` — the only door the
/// core leaves open, and the one the file reader uses for the same answer.
fn ordinal_of(id: ShapeId) -> u16 {
    id.to_string()
        .parse::<NonZeroU16>()
        .expect("ShapeId displays its NonZeroU16")
        .get()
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
    let mut diagram = Diagram::numbered_from(description.next_id);
    for entry in description.shapes {
        diagram = diagram.add_under(entry.id(), entry.shape.into());
    }

    Ok(render_diagram(&diagram, window))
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
/// description text, `serialize` writes it back, and `render` draws the diagram that
/// stands now.
#[wasm_bindgen]
pub struct MonospaceSession {
    session: Session,
}

#[wasm_bindgen]
impl MonospaceSession {
    /// Opens `json` as a session with no history behind it.
    ///
    /// The text is what `monospace_description::parse` reads, which is the same text
    /// `serialize` writes. An empty diagram is that call with
    /// `{"next_id": 1, "shapes": []}`; no second constructor is offered.
    ///
    /// # Errors
    ///
    /// Throws when `json` is not a description this build reads, carrying the parser's
    /// message.
    #[wasm_bindgen(js_name = open)]
    pub fn open(json: &str) -> Result<MonospaceSession, JsValue> {
        let session = open_description(json).map_err(|message| thrown(&message))?;
        Ok(Self { session })
    }

    /// Carries `command` out and answers the id of the figure the recorded step
    /// touched, or `null` when the command changed nothing and recorded no step.
    ///
    /// # Errors
    ///
    /// Throws when the command is malformed, carrying the deserialization message, and
    /// leaves the session and its history exactly as they were.
    pub fn perform(&mut self, command: JsValue) -> Result<JsValue, JsValue> {
        let command: CommandInput =
            serde_wasm_bindgen::from_value(command).map_err(|error| thrown(&error.to_string()))?;
        let (session, affected) =
            perform_command(&self.session, command.into()).map_err(|message| thrown(&message))?;
        self.session = session;
        Ok(id_or_null(affected))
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

    /// Gives the step behind the position back, answering the id it touched, or
    /// `null` at the oldest position.
    pub fn undo(&mut self) -> JsValue {
        let (session, affected) = undo_session(&self.session);
        self.session = session;
        id_or_null(affected)
    }

    /// Carries the step ahead of the position out again, answering the id it touched,
    /// or `null` at the newest position.
    pub fn redo(&mut self) -> JsValue {
        let (session, affected) = redo_session(&self.session);
        self.session = session;
        id_or_null(affected)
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
}

/// Opens description text as a session with an empty history.
fn open_description(json: &str) -> Result<Session, String> {
    parse_description(json)
        .map(Session::new)
        .map_err(|error| error.to_string())
}

/// The canonical description text of the diagram a session holds now.
fn serialize_session(session: &Session) -> Result<String, String> {
    serialize_description(session.diagram()).map_err(|error| error.to_string())
}

/// Carries `command` out, answering the session it leaves and the id of the figure the
/// recorded step touched, or `None` when it changed nothing.
///
/// **A command changed nothing exactly when the serialized diagram is identical before
/// and after the call.** The editing layer records no step for a no-op, but it has no
/// position or step count to ask, so the boundary compares the canonical text it can
/// already serialize. That comparison also tells a new step apart from a second step
/// that touched the same id.
fn perform_command(
    session: &Session,
    command: EditingCommand,
) -> Result<(Session, Option<ShapeId>), String> {
    let before = serialize_session(session)?;
    let next = session.perform(command);
    let after = serialize_session(&next)?;

    if before == after {
        return Ok((session.clone(), None));
    }

    let affected = next
        .affected_by_undo()
        .expect("a recorded step answers the figure it touched");
    Ok((next, Some(affected)))
}

/// Adds `shape` and answers the session it leaves beside the id the diagram assigned.
fn add_shape(session: &Session, shape: DiagramShape) -> (Session, ShapeId) {
    session.add(shape)
}

/// Gives the step behind the position back, answering the id it touched.
fn undo_session(session: &Session) -> (Session, Option<ShapeId>) {
    if session.can_undo() {
        (session.undo(), session.affected_by_undo())
    } else {
        (session.clone(), None)
    }
}

/// Carries the step ahead of the position out again, answering the id it touched.
fn redo_session(session: &Session) -> (Session, Option<ShapeId>) {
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

/// An affected id as JavaScript's number, or `null` when there is none.
fn id_or_null(id: Option<ShapeId>) -> JsValue {
    id.map_or(JsValue::NULL, |id| JsValue::from(ordinal_of(id)))
}

/// Serializes a value at this boundary with missing fields as `null`, not
/// `undefined`: the facade promises `null` for an untouched owner and for an id that a
/// call has none of.
fn to_js<T>(value: &T) -> Result<JsValue, JsValue>
where
    T: Serialize,
{
    let serializer = serde_wasm_bindgen::Serializer::new().serialize_missing_as_null(true);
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
    use monospace_editing::Command as EditingCommand;

    use super::{
        CommandInput, Description, RenderedPicture, ShapeInput, WindowRect, add_shape,
        open_description, perform_command, render_description, render_session, serialize_session,
        undo_session,
    };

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
        assert_eq!(affected, Some(id(1)));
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
        assert_eq!(affected, Some(id(1)));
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
        assert_eq!(affected, Some(id(1)));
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

        let (missing, affected) = perform_command(
            &silent,
            EditingCommand::Move {
                id: id(99),
                by: delta(1, 0),
            },
        )
        .expect("a move of a figure the diagram does not hold is valid");
        assert_eq!(affected, None, "a figure not held changes nothing");
        assert_eq!(
            serialize_session(&missing).expect("the unchanged session serializes"),
            moved_text
        );
        assert!(
            missing.can_undo() && !missing.can_redo(),
            "a no-op discards no branch"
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

    /// Rule 7 — an untouched cell is `null`, not `undefined`: the wire picture's
    /// absent owners serialize as JSON null, which is what the facade promises.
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

    /// D3 — every arm of the wire `Command` maps to exactly one editing command, with
    /// its ids, displacements, endpoint and anchor spellings carried through.
    #[test]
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
            { "kind": "remove", "id": 17 }
        ]"#;
        let commands: Vec<CommandInput> =
            serde_json::from_str(wire).expect("every arm is well formed");

        let mapped: Vec<EditingCommand> = commands.into_iter().map(Into::into).collect();

        assert_eq!(
            mapped,
            vec![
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
            ]
        );
        assert_eq!(mapped.len(), 18, "one case per editing command");
    }
}
