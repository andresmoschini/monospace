/**
 * The hand-written TypeScript facade for `monospace-wasm`.
 *
 * This file declares the plain-object surface the generated module exports; the
 * generated JavaScript and wasm sit behind it. It is written by hand rather than
 * taken from the generator's own declarations, which describe the glue it emitted
 * (a DTO arriving as `any`) instead of the objects a caller writes — see spec #454,
 * decision D2, and #450's D4, which this facade inherits.
 *
 * The spellings are the description format's own: the envelope `next_id` and
 * `shapes`, each shape carrying the `id` it is held under, connector endpoints with
 * their `at`, `leaving` (on point endpoints only) and `terminal`. What the types
 * cannot refuse — a zero `next_id`, a `fill` of more than one grapheme cluster, a
 * window size that is not a whole number — the Rust boundary refuses at runtime,
 * naming the field.
 */

/** Renders a typed description object into the caller's window. Stateless: the same
 * description and window answer the same picture on every call, and a refusal on one
 * call leaves the next untouched. Throws, naming the field, on a malformed
 * description or window. */
export declare function renderDescription(
  description: Description,
  window: WindowRect,
): RenderedPicture;

/** A drawing specified as an object: the ordinal the next shape takes, and the
 * figures in drawing order — the last entry decides a shared cell. */
export interface Description {
  next_id: number;
  shapes: DescriptionShape[];
}

/** One figure of a description, held under the `id` it carries. */
export type DescriptionShape =
  DescriptionBoxShape | DescriptionLineShape | DescriptionConnectorShape;

/** A box: position, size, stroke, and optionally a fill glyph and centred text. */
export interface DescriptionBoxShape {
  kind: "box";
  id: number;
  at: { x: number; y: number };
  size: { width: number; height: number };
  stroke: string;
  fill?: string;
  text?: string;
}

/** A line: position, length, orientation and stroke. */
export interface DescriptionLineShape {
  kind: "line";
  id: number;
  at: { x: number; y: number };
  len: number;
  orientation: "horizontal" | "vertical";
  stroke: string;
}

/** A connector: two endpoints and a stroke. */
export interface DescriptionConnectorShape {
  kind: "connector";
  id: number;
  from: DescriptionEndpoint;
  to: DescriptionEndpoint;
  stroke: string;
}

/** One endpoint of a connector. A point endpoint states its `leaving` direction; a
 * reference endpoint derives it from its anchor and must not carry one. */
export type DescriptionEndpoint = DescriptionPointEndpoint | DescriptionReferenceEndpoint;

/** An endpoint standing at a free point, leaving in a stated direction. */
export interface DescriptionPointEndpoint {
  at: DescriptionPointAt;
  leaving: Direction;
  terminal: Terminal;
}

/** An endpoint hanging from one side of another figure, gap included or not. */
export interface DescriptionReferenceEndpoint {
  at: DescriptionReferenceAt;
  terminal: Terminal;
}

/** Where an endpoint stands when it stands at a point of its own. */
export interface DescriptionPointAt {
  kind: "point";
  x: number;
  y: number;
}

/** Where an endpoint stands when it hangs from a figure: which shape, which of its
 * four sides, and an optional gap — `offset` in screen axes, `out` in the side's own. */
export interface DescriptionReferenceAt {
  kind: "reference";
  shape: number;
  anchor: Anchor;
  offset?: { dx: number; dy: number };
  out?: number;
}

/** One of a figure's four sides. There is no corner and no center. */
export type Anchor = "top" | "right" | "bottom" | "left";

/** The direction a connector endpoint leaves in. */
export type Direction = "up" | "right" | "down" | "left";

/** What an endpoint contributes to its own cell: one chosen glyph, one symbol in a
 * named style, or one arm of the connector's stroke. */
export type Terminal =
  { kind: "glyph"; glyph: string } | { kind: "symbol"; style: string } | { kind: "arm" };

/** The rectangle a picture is drawn into: origin plus size, the caller's choice. */
export interface WindowRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** The picture one call answers: the text, and who decided each of its cells.
 * `owners[r][c]` is the id of the front-most figure that decided that cell of the
 * window, or `null` where none did — exactly `height` rows of `width` entries,
 * aligned with the text. */
export interface RenderedPicture {
  text: string;
  owners: (number | null)[][];
}
