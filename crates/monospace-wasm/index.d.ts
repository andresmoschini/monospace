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

/** A cell coordinate in diagram space. */
export interface Pos {
  x: number;
  y: number;
}

/** The rectangle a figure reaches: origin plus size. */
export interface Bounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** One of a figure's four sides resolved to the cell it stands on and the direction a
 * connector leaves it in. */
export interface ResolvedAnchor {
  anchor: Anchor;
  cell: Pos;
  leaving: Direction;
}

/** One connector endpoint resolved to the cells a client overlays: where its terminal
 * stands (includes `offset` and the effective `out`), the base anchor cell on the
 * target figure (without either gap), or `null` for a free point, and the direction it
 * leaves in. */
export interface ResolvedEndpoint {
  terminalCell: Pos;
  anchorCell: Pos | null;
  leaving: Direction;
}

/** One figure's resolved geometry. A box or a line carries its bounds and its four
 * cardinal anchors in canonical `[top, right, bottom, left]` order; a connector carries
 * both endpoints, each `null` when the endpoint is a reference that does not resolve. */
export type ShapeGeometry =
  | {
      id: number;
      kind: "box";
      bounds: Bounds;
      /** Always 4 entries in canonical order: top, right, bottom, left. */
      anchors: [ResolvedAnchor, ResolvedAnchor, ResolvedAnchor, ResolvedAnchor];
    }
  | {
      id: number;
      kind: "line";
      bounds: Bounds;
      orientation: "horizontal" | "vertical";
      /** Always 4 entries in canonical order: top, right, bottom, left. */
      anchors: [ResolvedAnchor, ResolvedAnchor, ResolvedAnchor, ResolvedAnchor];
    }
  | {
      id: number;
      kind: "connector";
      /** `null` when the endpoint is an unresolved reference. */
      from: ResolvedEndpoint | null;
      /** `null` when the endpoint is an unresolved reference. */
      to: ResolvedEndpoint | null;
    };

/** Answers the resolved geometry of every figure in a typed description object, in
 * drawing order (back-to-front), without a window. Stateless: the same description
 * answers the same geometry every call. Throws, naming the field, on the same
 * malformed descriptions `renderDescription` refuses. */
export declare function geometryDescription(description: Description): ShapeGeometry[];

/** The scope a recorded step touched: a figure id, or `"whole"` for a whole-diagram
 * step. */
export type Affected = number | "whole";

/** The answer of `perform`: the command applied and recorded one step, it is
 * applicable but changed nothing, or it violates a precondition of the current
 * diagram — the last naming its `reason`. */
export type PerformResult =
  { kind: "applied"; affected: Affected } | { kind: "noop" } | { kind: "invalid"; reason: string };

/** The answer of `preview`: the same three outcomes as `perform`, with the picture
 * of the window and the resolved geometry of the diagram the command would leave. */
export type PreviewResult =
  | {
      kind: "applied";
      affected: Affected;
      picture: RenderedPicture;
      geometry: ShapeGeometry[];
    }
  | { kind: "noop" }
  | { kind: "invalid"; reason: string };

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
 * text, `describe` snapshots the diagram as an object, `render` draws a window of it,
 * `geometry` answers the resolved geometry of every figure, and `preview` simulates a
 * command without touching the session or its history. Ids are the diagram's nonzero
 * identities carried as numbers, and a call that has no id to answer answers `null`,
 * never `undefined`. `free()` releases the object, and any call after it throws. */
export class MonospaceSession {
  private constructor();

  /** Opens description text as a session with no history behind it. An empty diagram
   * is `{"next_id": 1, "shapes": []}`. Throws, carrying the parser's message, when
   * the text is not a description this build reads. */
  static open(json: string): MonospaceSession;

  /** Opens a plain description object with no history behind it. Throws, naming
   * the field, when the description is malformed. */
  static open(description: Description): MonospaceSession;

  /** Carries a command out and answers its outcome: `applied` with the scope the
   * recorded step touched (a figure id, or `"whole"`), `noop` when the command is
   * applicable but changes nothing, or `invalid` with the reason when it violates a
   * precondition of the current diagram. `noop` and `invalid` leave the diagram,
   * the history and any pending redo step untouched. Throws, naming what is wrong,
   * on a malformed command (or a `batch` nested deeper than 64 levels) and leaves
   * the session untouched. */
  perform(command: Command): PerformResult;

  /** Simulates a command against the current diagram without changing the session or
   * its history, answering the same three outcomes as `perform`; on `applied` the
   * answer also carries the picture of the window and the resolved geometry of the
   * diagram the command would leave. Throws, naming what is wrong, on a malformed
   * command or window (or a `batch` nested deeper than 64 levels). */
  preview(command: Command, window: WindowRect): PreviewResult;

  /** Adds a figure to the front of the drawing order, records a step and answers the
   * id the diagram assigned. Throws, naming what is wrong, on a malformed shape. */
  add(shape: ShapeInput): number;

  /** Gives the step behind the position back, answering the id it touched,
   * `"whole"` for a whole-diagram step, or `null` at the oldest position. */
  undo(): Affected | null;

  /** Carries the step ahead of the position out again, answering the id it touched,
   * `"whole"` for a whole-diagram step, or `null` at the newest position. */
  redo(): Affected | null;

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

  /** The resolved geometry of every figure in the diagram that stands now, in drawing
   * order (back-to-front), independent of any window. */
  geometry(): ShapeGeometry[];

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
  | { kind: "import"; diagram: Description }
  | { kind: "setEndpointPoint"; id: number; end: End; at: Pos; leaving?: Direction }
  | { kind: "batch"; commands: Command[] };
