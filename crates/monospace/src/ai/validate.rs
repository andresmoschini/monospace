//! Candidate JSON normalization and typed core-aligned validation for AI outputs.
//!
//! Validation runs in three stages:
//! 1. On raw JSON: [`strip_null_fields`], [`normalize_next_id`], and duplicate shape-id detection
//!    (before `Diagram::add_under` could silently deduplicate repeated ids).
//! 2. Parse with [`monospace_description::parse`] FIRST so the description format remains the sole
//!    structural parser.
//! 3. Typed semantic diagnostics on `(&Diagram, &GlyphCatalog)`:
//!    - Standalone stroke and connector symbol style validation by querying [`GlyphCatalog`]
//!      directly (zero hardcoded style tables).
//!    - Box minimum `2×2` and label overflow using [`monospace_core::Text::width`] and
//!      [`monospace_core::Text::height`] (zero `unicode-segmentation` dependency).
//!    - Broken connector references and connector-to-connector references.
//!    - Footprint span `<= 65_535` cells per axis (no throwaway proof-render).
//!    - Alphanumeric `fill` glyphs and negative `i16` coordinates are permitted, matching
//!      `monospace-core` and the TUI's free `i16` camera.

use std::collections::HashSet;

use monospace_core::{
    Buffer, Direction, FootprintSink, GlyphCatalog, GlyphKey, Pos, Size, Stroke, Symbol,
    SymbolCell, Terminal, Window,
};
use monospace_diagram::{Diagram, Endpoint, EndpointAt, Shape};
use serde_json::{Map, Value};

/// Shape ids are `u16` in the description format, so one past `65_535` cannot be normalized.
const MAX_U16_ID: u64 = 65_535;

/// Maximum cells accepted on either axis of a candidate footprint (`u16::MAX`).
const MAX_FOOTPRINT_AXIS_CELLS: i64 = 65_535;

/// Outcome of validating a raw candidate string returned by the Worker.
pub(crate) enum CandidateValidation {
    /// The candidate parsed and passed every semantic and footprint check.
    Accepted { diagram: Diagram },
    /// The candidate failed validation; `refused_candidate` is the cleaned/normalized JSON when
    /// either normalization step applied, or the original candidate string otherwise.
    Refused {
        refused_candidate: String,
        error: String,
    },
}

/// Extracts a positive integer shape id from a JSON shape object, if present.
fn positive_integer_id(shape: &Value) -> Option<u64> {
    let id = shape.as_object()?.get("id")?;
    if let Some(n) = id.as_u64() {
        return (n > 0).then_some(n);
    }
    if let Some(f) = id.as_f64()
        && f.is_finite()
        && f > 0.0
        && f.fract() == 0.0
        && f <= f64::from(u32::MAX)
    {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked finite, positive, zero fractional part, and <= u32::MAX"
        )]
        return Some(f as u64);
    }
    None
}

/// Recursively removes every `null`-valued property from JSON objects, returning the cleaned value
/// and whether any property was stripped.
///
/// Array elements are recursed into, and `null` entries inside arrays are preserved verbatim.
#[must_use]
pub(crate) fn strip_null_fields(value: Value) -> (Value, bool) {
    match value {
        Value::Array(items) => {
            let mut changed = false;
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let (stripped, item_changed) = strip_null_fields(item);
                changed |= item_changed;
                out.push(stripped);
            }
            (Value::Array(out), changed)
        }
        Value::Object(map) => {
            let mut changed = false;
            let mut out = Map::with_capacity(map.len());
            for (key, entry) in map {
                if entry.is_null() {
                    changed = true;
                    continue;
                }
                let (stripped, entry_changed) = strip_null_fields(entry);
                changed |= entry_changed;
                out.insert(key, stripped);
            }
            (Value::Object(out), changed)
        }
        other => (other, false),
    }
}

/// Overwrites `next_id` with one greater than the largest positive integer shape id, or `1` when
/// there is none.
///
/// Returns `(value, false)` unchanged when `value` is not an object with a `shapes` array, or when
/// the largest shape id is `>= 65_535` (leaving it for validation to refuse).
#[must_use]
pub(crate) fn normalize_next_id(value: Value) -> (Value, bool) {
    let Value::Object(mut map) = value else {
        return (value, false);
    };

    let Some(shapes) = map.get("shapes").and_then(Value::as_array) else {
        return (Value::Object(map), false);
    };

    let mut largest: Option<u64> = None;
    for shape in shapes {
        if let Some(id) = positive_integer_id(shape)
            && largest.is_none_or(|prev| id > prev)
        {
            largest = Some(id);
        }
    }

    if largest.is_some_and(|max| max >= MAX_U16_ID) {
        return (Value::Object(map), false);
    }

    let next_id = largest.map_or(1, |max| max + 1);
    map.insert("next_id".to_owned(), Value::from(next_id));
    (Value::Object(map), true)
}

/// Detects duplicate shape ids on the raw JSON `shapes` array before [`monospace_description::parse`]
/// hands them to `Diagram::add_under` (which overwrites repeated ids).
fn duplicate_id_diagnostics(value: &Value) -> Vec<String> {
    let Some(shapes) = value
        .as_object()
        .and_then(|obj| obj.get("shapes"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };

    let mut seen = HashSet::new();
    let mut problems = Vec::new();
    for shape in shapes {
        if let Some(id) = positive_integer_id(shape)
            && !seen.insert(id)
        {
            problems.push(format!("Duplicate shape id {id}"));
        }
    }
    problems
}

/// Returns whether `catalog` defines a complete standalone glyph table for `stroke` (every
/// non-empty arm combination `1..16` draws a glyph).
fn is_standalone_stroke(stroke: &Stroke, catalog: &GlyphCatalog) -> bool {
    (1u8..16).all(|mask| {
        let side = |bit: u8| (mask & bit != 0).then(|| stroke.clone());
        catalog
            .glyph(&GlyphKey {
                top: side(0b0001),
                right: side(0b0010),
                bottom: side(0b0100),
                left: side(0b1000),
            })
            .is_some()
    })
}

/// Maps a connector endpoint's leaving direction to the directional [`Symbol`] `monospace-core`
/// draws (pointing opposite the leaving direction).
const fn symbol_for_leaving(leaving: Direction) -> Symbol {
    match leaving {
        Direction::Up => Symbol::DirectionDown,
        Direction::Right => Symbol::DirectionLeft,
        Direction::Down => Symbol::DirectionUp,
        Direction::Left => Symbol::DirectionRight,
    }
}

fn check_endpoint(
    connector_id: monospace_core::ShapeId,
    endpoint: &Endpoint,
    diagram: &Diagram,
    catalog: &GlyphCatalog,
    problems: &mut Vec<String>,
) {
    if let Terminal::Symbol { style } = &endpoint.terminal {
        let cell = SymbolCell {
            symbol: symbol_for_leaving(endpoint.leaving()),
            style: style.clone(),
        };
        if catalog.symbol(&cell).is_none() {
            problems.push(format!(
                "Connector {connector_id} uses unknown symbol style \"{}\"",
                style.0
            ));
        }
    }

    if let EndpointAt::Reference(reference) = endpoint.at {
        match diagram.get(reference.id) {
            None => problems.push(format!(
                "Connector {connector_id} references missing shape {}",
                reference.id
            )),
            Some(Shape::Connector { .. }) => problems.push(format!(
                "Connector {connector_id} references connector shape {}",
                reference.id
            )),
            Some(_) => {}
        }
    }
}

/// Runs typed semantic diagnostics on a parsed [`Diagram`] against `catalog`.
#[must_use]
pub(crate) fn collect_semantic_diagnostics(
    diagram: &Diagram,
    catalog: &GlyphCatalog,
) -> Vec<String> {
    let mut problems = Vec::new();

    for (id, shape) in diagram.shapes() {
        let (kind_label, stroke) = match shape {
            Shape::Box { stroke, .. } => ("Box", stroke),
            Shape::Line { stroke, .. } => ("Line", stroke),
            Shape::Connector { stroke, .. } => ("Connector", stroke),
        };
        if !is_standalone_stroke(stroke, catalog) {
            problems.push(format!(
                "{kind_label} {id} uses unsupported or non-standalone stroke \"{}\"",
                stroke.0
            ));
        }

        match shape {
            Shape::Box { size, text, .. } => {
                if size.width < 2 || size.height < 2 {
                    problems.push(format!("Box {id} is smaller than 2 by 2"));
                }
                if let Some(text) = text {
                    let interior_width = size.width.saturating_sub(2);
                    let interior_height = size.height.saturating_sub(2);
                    if text.width() > interior_width {
                        problems.push(format!(
                            "Box {id} has a label line longer than the box interior"
                        ));
                    }
                    let non_empty = text.width() > 0 || text.height() > 1;
                    if non_empty && text.height() > interior_height {
                        problems.push(format!(
                            "Box {id} has more label lines than fit inside the box"
                        ));
                    }
                }
            }
            Shape::Line { .. } => {}
            Shape::Connector { from, to, .. } => {
                check_endpoint(id, from, diagram, catalog, &mut problems);
                check_endpoint(id, to, diagram, catalog, &mut problems);
            }
        }
    }

    let mut measure_buf = Buffer::new(Window {
        origin: Pos { x: 0, y: 0 },
        size: Size {
            width: 0,
            height: 0,
        },
    });
    let footprint = {
        let mut sink = FootprintSink::new(&mut measure_buf);
        diagram.draw(&mut sink);
        sink.footprint()
    };

    if let Some(fp) = footprint {
        let span_x = i64::from(fp.max.x) - i64::from(fp.min.x) + 1;
        let span_y = i64::from(fp.max.y) - i64::from(fp.min.y) + 1;
        if span_x > MAX_FOOTPRINT_AXIS_CELLS || span_y > MAX_FOOTPRINT_AXIS_CELLS {
            problems.push(format!(
                "Candidate footprint spans more than {MAX_FOOTPRINT_AXIS_CELLS} cells on an axis"
            ));
        }
    }

    problems
}

/// Validates a raw JSON candidate string returned by the Worker.
#[must_use]
pub(crate) fn validate_candidate(raw: &str, catalog: &GlyphCatalog) -> CandidateValidation {
    let parsed: Value = match serde_json::from_str(raw) {
        Ok(value) => value,
        Err(error) => {
            return CandidateValidation::Refused {
                refused_candidate: raw.to_owned(),
                error: error.to_string(),
            };
        }
    };

    let (stripped, nulls_changed) = strip_null_fields(parsed);
    let (normalized, id_changed) = normalize_next_id(stripped);
    let cleaned_json = match serde_json::to_string(&normalized) {
        Ok(text) => text,
        Err(error) => {
            return CandidateValidation::Refused {
                refused_candidate: raw.to_owned(),
                error: error.to_string(),
            };
        }
    };
    let refused_candidate = if nulls_changed || id_changed {
        cleaned_json.clone()
    } else {
        raw.to_owned()
    };

    let duplicate_ids = duplicate_id_diagnostics(&normalized);

    let diagram = match monospace_description::parse(&cleaned_json) {
        Ok(diagram) => diagram,
        Err(error) => {
            return CandidateValidation::Refused {
                refused_candidate,
                error: error.to_string(),
            };
        }
    };

    let mut diagnostics = duplicate_ids;
    diagnostics.extend(collect_semantic_diagnostics(&diagram, catalog));
    if !diagnostics.is_empty() {
        return CandidateValidation::Refused {
            refused_candidate,
            error: diagnostics.join("; "),
        };
    }

    CandidateValidation::Accepted { diagram }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strip_null_fields_removes_nested_null_properties_and_preserves_array_nulls() {
        let input = json!({
            "next_id": 2,
            "items": [1, null, { "a": null, "b": 2 }],
            "shapes": [
                {
                    "kind": "box",
                    "id": 1,
                    "fill": null,
                    "text": null,
                    "nested": { "keep": 1, "drop": null }
                }
            ]
        });

        let (cleaned, changed) = strip_null_fields(input);
        assert!(changed);
        assert_eq!(
            cleaned,
            json!({
                "next_id": 2,
                "items": [1, null, { "b": 2 }],
                "shapes": [
                    {
                        "kind": "box",
                        "id": 1,
                        "nested": { "keep": 1 }
                    }
                ]
            })
        );

        let (again, changed_again) = strip_null_fields(cleaned.clone());
        assert!(!changed_again);
        assert_eq!(again, cleaned);
    }

    #[test]
    fn normalize_next_id_sets_max_plus_one_or_one_when_empty_and_leaves_u16_max_alone() {
        let empty = json!({ "next_id": 99, "shapes": [] });
        let (normalized, changed) = normalize_next_id(empty);
        assert!(changed);
        assert_eq!(normalized["next_id"], json!(1));

        let non_empty = json!({
            "next_id": 1,
            "shapes": [
                { "kind": "box", "id": 3 },
                { "kind": "box", "id": 7 },
                { "kind": "box", "id": 2 }
            ]
        });
        let (normalized, changed) = normalize_next_id(non_empty);
        assert!(changed);
        assert_eq!(normalized["next_id"], json!(8));

        let at_limit = json!({
            "next_id": 65535,
            "shapes": [ { "kind": "box", "id": 65535 } ]
        });
        let (result, changed) = normalize_next_id(at_limit.clone());
        assert!(!changed);
        assert_eq!(result, at_limit);
    }

    #[test]
    fn accepts_alphanumeric_fill_negative_coordinates_and_grapheme_label_within_interior() {
        let catalog = monospace_glyph_sets::all();
        let raw = r#"{
            "next_id": 1,
            "shapes": [
                {
                    "kind": "box",
                    "id": 1,
                    "at": { "x": -10, "y": -5 },
                    "size": { "width": 4, "height": 3 },
                    "stroke": "light-round",
                    "fill": "A",
                    "text": "e\u0301a"
                },
                {
                    "kind": "line",
                    "id": 2,
                    "at": { "x": -20, "y": -3 },
                    "len": 4,
                    "orientation": "horizontal",
                    "stroke": "heavy"
                },
                {
                    "kind": "connector",
                    "id": 3,
                    "from": {
                        "at": { "kind": "point", "x": -15, "y": -1 },
                        "leaving": "right",
                        "terminal": { "kind": "symbol", "style": "solid" }
                    },
                    "to": {
                        "at": { "kind": "reference", "shape": 1, "anchor": "left" },
                        "terminal": { "kind": "arm" }
                    },
                    "stroke": "light"
                }
            ]
        }"#;

        match validate_candidate(raw, &catalog) {
            CandidateValidation::Accepted { diagram } => {
                assert_eq!(diagram.shape_count(), 3);
            }
            CandidateValidation::Refused { error, .. } => {
                panic!("alphanumeric fill and negative coordinates must be accepted: {error}");
            }
        }
    }

    #[test]
    fn refuses_duplicate_ids_and_preserves_cleaned_candidate_for_repair() {
        let catalog = monospace_glyph_sets::all();
        let raw = r#"{
            "next_id": 1,
            "shapes": [
                {
                    "kind": "box",
                    "id": 2,
                    "at": { "x": 0, "y": 0 },
                    "size": { "width": 4, "height": 3 },
                    "stroke": "light",
                    "fill": null
                },
                {
                    "kind": "line",
                    "id": 2,
                    "at": { "x": 5, "y": 0 },
                    "len": 3,
                    "orientation": "horizontal",
                    "stroke": "light"
                }
            ]
        }"#;

        let CandidateValidation::Refused {
            refused_candidate,
            error,
        } = validate_candidate(raw, &catalog)
        else {
            panic!("duplicate ids must be refused");
        };
        assert!(error.contains("Duplicate shape id 2"), "got: {error}");
        assert!(!refused_candidate.contains("null"));
        assert!(refused_candidate.contains("\"next_id\":3"));
    }

    #[test]
    fn validates_strokes_and_symbol_styles_against_glyph_catalog() {
        let full_catalog = monospace_glyph_sets::all();
        let light_only = GlyphCatalog::union([GlyphCatalog::light(), GlyphCatalog::solid()]);

        // Non-standalone mixing table name is refused even in full catalog.
        let mixing_stroke = r#"{
            "next_id": 2,
            "shapes": [
                {
                    "kind": "box",
                    "id": 1,
                    "at": { "x": 0, "y": 0 },
                    "size": { "width": 4, "height": 3 },
                    "stroke": "light-heavy"
                }
            ]
        }"#;
        let CandidateValidation::Refused { error, .. } =
            validate_candidate(mixing_stroke, &full_catalog)
        else {
            panic!("non-standalone stroke must be refused");
        };
        assert!(error.contains("non-standalone stroke"));

        // "double" stroke and "outline" symbol are valid in full_catalog but refused in light_only,
        // proving validation queries GlyphCatalog dynamically rather than using hardcoded lists.
        let double_and_outline = r#"{
            "next_id": 3,
            "shapes": [
                {
                    "kind": "box",
                    "id": 1,
                    "at": { "x": 0, "y": 0 },
                    "size": { "width": 4, "height": 3 },
                    "stroke": "double"
                },
                {
                    "kind": "connector",
                    "id": 2,
                    "from": {
                        "at": { "kind": "reference", "shape": 1, "anchor": "right" },
                        "terminal": { "kind": "symbol", "style": "outline" }
                    },
                    "to": {
                        "at": { "kind": "point", "x": 10, "y": 1 },
                        "leaving": "left",
                        "terminal": { "kind": "arm" }
                    },
                    "stroke": "light"
                }
            ]
        }"#;
        assert!(matches!(
            validate_candidate(double_and_outline, &full_catalog),
            CandidateValidation::Accepted { .. }
        ));
        let CandidateValidation::Refused { error, .. } =
            validate_candidate(double_and_outline, &light_only)
        else {
            panic!("narrow catalog must refuse double stroke and outline symbol");
        };
        assert!(error.contains("non-standalone stroke \"double\""));
        assert!(error.contains("unknown symbol style \"outline\""));
    }

    #[test]
    fn refuses_small_box_label_overflow_and_broken_or_connector_references() {
        let catalog = monospace_glyph_sets::all();
        let raw = r#"{
            "next_id": 5,
            "shapes": [
                {
                    "kind": "box",
                    "id": 1,
                    "at": { "x": 0, "y": 0 },
                    "size": { "width": 1, "height": 2 },
                    "stroke": "light",
                    "text": "ab\ncd"
                },
                {
                    "kind": "box",
                    "id": 2,
                    "at": { "x": 5, "y": 0 },
                    "size": { "width": 4, "height": 3 },
                    "stroke": "light",
                    "text": "abc"
                },
                {
                    "kind": "connector",
                    "id": 3,
                    "from": {
                        "at": { "kind": "reference", "shape": 99, "anchor": "right" },
                        "terminal": { "kind": "arm" }
                    },
                    "to": {
                        "at": { "kind": "point", "x": 12, "y": 1 },
                        "leaving": "left",
                        "terminal": { "kind": "arm" }
                    },
                    "stroke": "light"
                },
                {
                    "kind": "connector",
                    "id": 4,
                    "from": {
                        "at": { "kind": "reference", "shape": 3, "anchor": "right" },
                        "terminal": { "kind": "arm" }
                    },
                    "to": {
                        "at": { "kind": "point", "x": 15, "y": 1 },
                        "leaving": "left",
                        "terminal": { "kind": "arm" }
                    },
                    "stroke": "light"
                }
            ]
        }"#;

        let CandidateValidation::Refused { error, .. } = validate_candidate(raw, &catalog) else {
            panic!("invalid geometry and references must be refused");
        };
        assert!(error.contains("Box 1 is smaller than 2 by 2"));
        assert!(error.contains("Box 1 has a label line longer than the box interior"));
        assert!(error.contains("Box 1 has more label lines than fit inside the box"));
        assert!(error.contains("Box 2 has a label line longer than the box interior"));
        assert!(error.contains("Connector 3 references missing shape 99"));
        assert!(error.contains("Connector 4 references connector shape 3"));
    }

    #[test]
    fn refuses_footprint_span_exceeding_65535_cells_per_axis() {
        let catalog = monospace_glyph_sets::all();
        let raw = format!(
            r#"{{
                "next_id": 3,
                "shapes": [
                    {{
                        "kind": "box",
                        "id": 1,
                        "at": {{ "x": {}, "y": 0 }},
                        "size": {{ "width": 2, "height": 2 }},
                        "stroke": "light"
                    }},
                    {{
                        "kind": "box",
                        "id": 2,
                        "at": {{ "x": {}, "y": 0 }},
                        "size": {{ "width": 2, "height": 2 }},
                        "stroke": "light"
                    }}
                ]
            }}"#,
            i16::MIN,
            i16::MAX - 1
        );

        let CandidateValidation::Refused { error, .. } = validate_candidate(&raw, &catalog) else {
            panic!("65536-cell span must be refused");
        };
        assert!(error.contains("65535"), "got: {error}");
    }

    #[test]
    fn refuses_invalid_json_and_schema_errors_from_description_parser_first() {
        let catalog = monospace_glyph_sets::all();

        let CandidateValidation::Refused {
            refused_candidate,
            error,
        } = validate_candidate("{not json", &catalog)
        else {
            panic!("invalid JSON must be refused");
        };
        assert_eq!(refused_candidate, "{not json");
        assert_ne!(error, "");

        let missing_size = r#"{
            "next_id": 2,
            "shapes": [ { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "stroke": "light" } ]
        }"#;
        let CandidateValidation::Refused { error, .. } = validate_candidate(missing_size, &catalog)
        else {
            panic!("missing size field should fail monospace_description::parse");
        };
        assert!(error.contains("size"), "got: {error}");
    }
}
