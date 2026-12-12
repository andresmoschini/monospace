//! A typed description object in, a picture out: the stateless render slice of the
//! WebAssembly bindings.
//!
//! One exported function, `renderDescription(description, window)`, takes a drawing that
//! already exists as a plain object — the description format's envelope, shapes with
//! their ids, connector endpoints — and answers the text of those shapes drawn into the
//! caller's window, with each cell's owner beside it. No session, no state between
//! calls: the same object and window answer the same picture every time, and a refusal
//! on one call leaves the next call untouched because there is nothing to touch.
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

use std::num::NonZeroU16;

use monospace_core::{
    Buffer, Direction, Glyph, Offset, Orientation as CoreOrientation, OwnerReader, Pos,
    SymbolStyleName, Text, Window,
};
use monospace_diagram::{
    Anchor, Delta, Diagram, Endpoint as DiagramEndpoint, Reference, Shape as DiagramShape, ShapeId,
};
use serde::{Deserialize, Deserializer};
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

/// One entry in a description's `shapes` array, tagged by `kind`. Every variant
/// carries the `id` its shape is held under, required so leaving it out is refused by
/// name.
#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum ShapeDescription {
    Box {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
        at: PosDescription,
        size: SizeDescription,
        stroke: String,
        #[serde(default, deserialize_with = "deserialize_optional_glyph")]
        fill: Option<Glyph>,
        #[serde(default, deserialize_with = "deserialize_optional_text")]
        text: Option<Text>,
    },
    Line {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
        at: PosDescription,
        len: u16,
        orientation: Orientation,
        stroke: String,
    },
    Connector {
        #[serde(deserialize_with = "id")]
        id: NonZeroU16,
        from: Endpoint,
        to: Endpoint,
        stroke: String,
    },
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

impl ShapeDescription {
    /// The identity this entry's shape is held under, read before the shape converts:
    /// the figure carries no identity, the diagram holds the one written here.
    fn id(&self) -> ShapeId {
        match self {
            ShapeDescription::Box { id, .. }
            | ShapeDescription::Line { id, .. }
            | ShapeDescription::Connector { id, .. } => ShapeId::new(*id),
        }
    }
}

impl From<ShapeDescription> for DiagramShape {
    fn from(description: ShapeDescription) -> Self {
        match description {
            ShapeDescription::Box {
                at,
                size,
                stroke,
                fill,
                text,
                ..
            } => DiagramShape::Box {
                at: at.into(),
                size: size.into(),
                stroke: stroke.as_str().into(),
                fill,
                text,
            },
            ShapeDescription::Line {
                at,
                len,
                orientation,
                stroke,
                ..
            } => DiagramShape::Line {
                at: at.into(),
                len,
                orientation: orientation.into(),
                stroke: stroke.as_str().into(),
            },
            ShapeDescription::Connector {
                from, to, stroke, ..
            } => DiagramShape::Connector {
                from: from.into(),
                to: to.into(),
                stroke: stroke.as_str().into(),
            },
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
    shapes: Vec<ShapeDescription>,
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
    for shape in description.shapes {
        diagram = diagram.add_under(shape.id(), shape.into());
    }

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

    Ok(RenderedPicture { text, owners })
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
    serde_wasm_bindgen::to_value(&picture).map_err(|error| thrown(&error.to_string()))
}

/// A refusal as a JavaScript `Error`, so a caller's `catch` finds `message` and
/// `instanceof Error` holds the way TypeScript callers expect — a bare string throw
/// would leave both to whoever stringifies the catch.
fn thrown(message: &str) -> JsValue {
    JsValue::from(JsError::new(message))
}

#[cfg(test)]
mod tests {
    use super::{Description, RenderedPicture, WindowRect, render_description};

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
}
