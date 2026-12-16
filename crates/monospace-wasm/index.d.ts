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
 * their `at`, `leaving` (on point endpoints only) and `terminal`. The session adds a
 * command vocabulary tagged by `kind`, with lower camel case fields, ids as numbers,
 * displacements as `{ dx, dy }`, and a figure to add in the description's shape form
 * without the `id` the diagram assigns. What the types cannot refuse — a zero
 * `next_id`, a `fill` of more than one grapheme cluster, a window size that is not a
 * whole number — the Rust boundary refuses at runtime, naming the field.
 */

/** Renders a typed description object into the caller's window. Stateless: the same
 * description and window answer the same picture on every call, and a refusal on one
 * call leaves the next untouched. Throws, naming the field, on a malformed
 * description or window. */
export declare function renderDescription(
  description: Description,
  window: WindowRect,
): RenderedPicture;

/** The rectangle a drawing reaches: the smallest and largest coordinates it
 * stamped. The span can be 65536 cells (`i16` coordinates from -32768 to
 * 32767), which no `WindowRect` holds. */
export interface Footprint {
  min: { x: number; y: number };
  max: { x: number; y: number };
}

/** Answers the footprint of a typed description object without a window, or `null`
 * when nothing was stamped. Stateless: the same description answers the same
 * footprint every call. Throws, naming the field, on the same malformed descriptions
 * `renderDescription` refuses. */
export declare function footprintDescription(description: Description): Footprint | null;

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
  leaving?: never;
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
  offset?: Delta;
  out?: number;
}

/** A displacement in cells, along each screen axis: `dx` grows right, `dy` down. */
export interface Delta {
  dx: number;
  dy: number;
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

/** A stateful editing session over one diagram.
 *
 * `open` takes description text or a plain description object; `perform` and `add`
 * record steps; `undo` and `redo` walk the history. `serialize` writes description
 * text, `describe` snapshots the diagram as an object, and `render` draws a window
 * of it. Ids are the diagram's nonzero identities
 * carried as numbers, and a call that has no id to answer answers `null`, never
 * `undefined`. `free()` releases the object, and any call after it throws. */
export class MonospaceSession {
  private constructor();

  /** Opens description text as a session with no history behind it. An empty diagram
   * is `{"next_id": 1, "shapes": []}`. Throws, carrying the parser's message, when
   * the text is not a description this build reads. */
  static open(json: string): MonospaceSession;

  /** Opens a plain description object with no history behind it. Throws, naming
   * the field, when the description is malformed. */
  static open(description: Description): MonospaceSession;

  /** Carries a command out and answers the id of the figure the recorded step
   * touched, `"whole"` for a whole-diagram command, or `null` when the command
   * changed nothing and recorded no step. Throws, naming what is wrong, on a
   * malformed command and leaves the session untouched. */
  perform(command: Command): number | "whole" | null;

  /** Adds a figure to the front of the drawing order, records a step and answers the
   * id the diagram assigned. Throws, naming what is wrong, on a malformed shape. */
  add(shape: ShapeInput): number;

  /** Gives the step behind the position back, answering the id it touched,
   * `"whole"` for a whole-diagram step, or `null` at the oldest position. */
  undo(): number | "whole" | null;

  /** Carries the step ahead of the position out again, answering the id it touched,
   * `"whole"` for a whole-diagram step, or `null` at the newest position. */
  redo(): number | "whole" | null;

  /** Whether there is a step behind the position. */
  canUndo(): boolean;

  /** Whether there is a step ahead of the position. */
  canRedo(): boolean;

  /** The diagram that stands now, as description text. Opening that text reproduces
   * the diagram with an empty history. */
  serialize(): string;

  /** A fresh, canonical snapshot of the diagram in drawing order. Mutating it
   * does not change the session. */
  describe(): Description;

  /** Draws the diagram that stands now into a window, answering the text and who
   * decided each cell. Throws, naming the field, on a malformed window. */
  render(window: WindowRect): RenderedPicture;

  /** The footprint of the diagram that stands now: the smallest and largest
   * coordinates its drawing stamps, or `null` when nothing was stamped. Measured on
   * each call, never cached. The span can be 65536 cells, which no `WindowRect`
   * holds. */
  footprint(): Footprint | null;

  /** Releases the object; any call after it throws. */
  free(): void;
}

/** A figure to add: the description's box, line or connector without the `id` the
 * diagram assigns. */
export type ShapeInput =
  | Omit<DescriptionBoxShape, "id">
  | Omit<DescriptionLineShape, "id">
  | Omit<DescriptionConnectorShape, "id">;

/** One connector endpoint named by a command. */
export type End = "from" | "to";

/** One thing a caller means to do to the current diagram, tagged by `kind`. */
export type Command =
  | { kind: "move"; id: number; by: Delta }
  | { kind: "resize"; id: number; by: Delta }
  | { kind: "rotateLine"; id: number }
  | { kind: "setStroke"; id: number; stroke: string }
  | { kind: "setText"; id: number; text: string | null }
  | { kind: "invertTerminals"; id: number }
  | { kind: "moveEndpoint"; id: number; end: End; by: Delta; out: number }
  | { kind: "resetEndpoint"; id: number; end: End }
  | { kind: "setEndpointTerminal"; id: number; end: End; terminal: Terminal }
  | { kind: "detachEndpoint"; id: number; end: End }
  | { kind: "setEndpointLeaving"; id: number; end: End; leaving: Direction }
  | { kind: "hang"; id: number; end: End; target: number; anchor: Anchor }
  | { kind: "forward"; id: number }
  | { kind: "backward"; id: number }
  | { kind: "toFront"; id: number }
  | { kind: "toBack"; id: number }
  | { kind: "add"; shape: ShapeInput }
  | { kind: "remove"; id: number }
  | { kind: "clear" }
  | { kind: "import"; diagram: Description };
