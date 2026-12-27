/**
 * A drawing specified as a typed object, rendered, opened in a session and
 * inspected as an object. A separate session opens description text, runs every
 * command arm, walks its history and serializes back.
 *
 * The quality gate typechecks this file against the hand-written facade (`index.d.ts`).
 * The release smoke test also runs it against the packaged WebAssembly module.
 */
import {
  MonospaceSession,
  footprintDescription,
  geometryDescription,
  renderDescription,
} from "./index.js";
import type {
  Affected,
  Command,
  Description,
  Footprint,
  PerformResult,
  PreviewResult,
  ShapeGeometry,
} from "./index.js";

// Typecheck the factory-only contract without executing the invalid constructor.
if (false) {
  // @ts-expect-error Use MonospaceSession.open to create a session.
  new MonospaceSession();
}

/** Asserts a `perform` or `preview` answer is `applied` with the expected scope. */
function assertApplied(
  result: PerformResult | PreviewResult,
  affected: Affected,
  label: string,
): void {
  if (result.kind !== "applied" || result.affected !== affected) {
    throw new Error(
      `${label} must be applied with affected ${String(affected)}, got ${JSON.stringify(result)}`,
    );
  }
}

/** Asserts a `perform` or `preview` answer is `noop`. */
function assertNoop(result: PerformResult | PreviewResult, label: string): void {
  if (result.kind !== "noop") {
    throw new Error(`${label} must be noop, got ${JSON.stringify(result)}`);
  }
}

/** Asserts a `perform` or `preview` answer is `invalid` with a reason mentioning `needle`. */
function assertInvalid(result: PerformResult | PreviewResult, needle: string, label: string): void {
  if (result.kind !== "invalid" || !result.reason.includes(needle)) {
    throw new Error(`${label} must be invalid mentioning ${needle}, got ${JSON.stringify(result)}`);
  }
}

const drawing: Description = {
  next_id: 28,
  shapes: [
    {
      kind: "box",
      id: 1,
      at: { x: 0, y: 0 },
      size: { width: 4, height: 3 },
      stroke: "light",
      fill: "░",
    },
    {
      kind: "box",
      id: 3,
      at: { x: 46, y: 17 },
      size: { width: 15, height: 12 },
      stroke: "light",
      fill: "░",
    },
    {
      kind: "connector",
      id: 10,
      from: {
        at: {
          kind: "reference",
          shape: 3,
          anchor: "right",
          offset: { dx: 0, dy: 0 },
        },
        terminal: { kind: "arm" },
      },
      to: {
        at: {
          kind: "reference",
          shape: 1,
          anchor: "bottom",
          offset: { dx: 1, dy: 0 },
          out: 1,
        },
        terminal: { kind: "symbol", style: "solid" },
      },
      stroke: "light",
    },
    {
      kind: "box",
      id: 27,
      at: { x: 0, y: 15 },
      size: { width: 27, height: 6 },
      stroke: "light",
      text: "Hello\nWorld!",
    },
  ],
};

const picture = renderDescription(drawing, {
  x: -1,
  y: -1,
  width: 62,
  height: 31,
});

// A filled interior cell of the first box (window origin -1,-1 puts plane (1,1) at
// row 2, column 2), decided by shape 1.
if (picture.owners[2]?.[2] !== 1) {
  throw new Error(`expected shape 1 at owners[2][2], got ${String(picture.owners[2]?.[2])}`);
}

console.log(picture.text);

const fromObject = MonospaceSession.open(drawing);
if (fromObject.canUndo() || fromObject.canRedo()) {
  throw new Error("opening an object must start with an empty history");
}
const snapshot: Description = fromObject.describe();
const originalCount = snapshot.shapes.length;
if (snapshot.next_id !== drawing.next_id || originalCount !== drawing.shapes.length) {
  throw new Error("describe must return the shapes and next id of the opened diagram");
}
const fromSnapshot = MonospaceSession.open(snapshot);
if (fromSnapshot.serialize() !== fromObject.serialize()) {
  throw new Error("reopening a described object must reproduce the diagram");
}
const firstShape = snapshot.shapes[0];
if (firstShape?.kind !== "box" || Object.getPrototypeOf(firstShape) !== Object.prototype) {
  throw new Error("describe must return plain shape objects");
}
const originalX = firstShape.at.x;
firstShape.at.x += 10;
snapshot.shapes.pop();
const fresh = fromObject.describe();
const freshFirstShape = fresh.shapes[0];
if (
  fresh.shapes.length !== originalCount ||
  freshFirstShape?.kind !== "box" ||
  freshFirstShape.at.x !== originalX
) {
  throw new Error("mutating a description snapshot must not change the diagram");
}
fromSnapshot.free();
fromObject.free();

// Untyped JavaScript can bypass the overloads; the exports still throw an Error.
function assertOpenRefuses(input: unknown, message: string): void {
  try {
    Reflect.apply(MonospaceSession.open, MonospaceSession, [input]);
  } catch (error) {
    if (error instanceof Error && error.message.includes(message)) return;
    throw error;
  }
  throw new Error(`open must throw an Error mentioning ${message}`);
}

class DescriptionInstance {
  next_id = 1;
  shapes = [];
}

for (const invalid of [42, null, [], new DescriptionInstance()]) {
  assertOpenRefuses(invalid, "plain description object");
}
assertOpenRefuses({ next_id: 0, shapes: [] }, "`next_id`");

// The stateful slice: open description text, carry every command arm out, walk the
// history and serialize back. The drawing holds a box, a line and a connector, so
// every command names a figure the diagram has when it runs.
const session = MonospaceSession.open(`{
  "next_id": 4,
  "shapes": [
    { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 },
      "size": { "width": 4, "height": 3 }, "stroke": "light" },
    { "kind": "line", "id": 2, "at": { "x": 6, "y": 0 }, "len": 3,
      "orientation": "horizontal", "stroke": "light" },
    { "kind": "connector", "id": 3,
      "from": { "at": { "kind": "reference", "shape": 1, "anchor": "right" },
                "terminal": { "kind": "arm" } },
      "to": { "at": { "kind": "point", "x": 9, "y": 2 }, "leaving": "left",
              "terminal": { "kind": "arm" } },
      "stroke": "light" }
  ]
}`);

const commands: Command[] = [
  { kind: "move", id: 1, by: { dx: 1, dy: 0 } },
  { kind: "resize", id: 1, by: { dx: 1, dy: 1 } },
  { kind: "rotateLine", id: 2 },
  { kind: "setStroke", id: 2, stroke: "double" },
  { kind: "setText", id: 1, text: "Hi" },
  { kind: "invertTerminals", id: 3 },
  { kind: "moveEndpoint", id: 3, end: "from", by: { dx: 1, dy: 0 }, out: 0 },
  { kind: "resetEndpoint", id: 3, end: "from" },
  { kind: "setEndpointTerminal", id: 3, end: "from", terminal: { kind: "arm" } },
  { kind: "detachEndpoint", id: 3, end: "from" },
  { kind: "setEndpointLeaving", id: 3, end: "from", leaving: "down" },
  { kind: "hang", id: 3, end: "from", target: 1, anchor: "right" },
  { kind: "setEndpointPoint", id: 3, end: "from", at: { x: 5, y: 1 }, leaving: "right" },
  { kind: "forward", id: 1 },
  { kind: "backward", id: 1 },
  { kind: "toFront", id: 1 },
  { kind: "toBack", id: 1 },
  {
    kind: "add",
    shape: {
      kind: "box",
      at: { x: 0, y: 5 },
      size: { width: 3, height: 2 },
      stroke: "light",
    },
  },
  { kind: "remove", id: 2 },
];

for (const command of commands) {
  const outcome: PerformResult = session.perform(command);
  if (outcome.kind === "invalid") {
    throw new Error(`${command.kind} must not be invalid: ${outcome.reason}`);
  }
}

if (!session.canUndo()) {
  throw new Error("the performed commands must leave something to undo");
}
const beforeUndo = session.serialize();
if (session.undo() === null) {
  throw new Error("undo must answer the id of the step it gave back");
}

// Rule 8: malformed commands must not mutate the diagram or replace the redo step.
const beforeRejectedCommands = session.serialize();
const canUndoBeforeRejection = session.canUndo();
const canRedoBeforeRejection = session.canRedo();
for (const command of [
  { kind: "move", id: 1, by: [1, 0] },
  { kind: "resize", id: 1, by: [1, 1] },
  { kind: "moveEndpoint", id: 3, end: "from", by: [1, 0], out: 0 },
] as const) {
  let refused = false;
  try {
    // @ts-expect-error Displacements require a { dx, dy } object, not an array.
    session.perform(command);
  } catch (error) {
    if (!(error instanceof Error) || !error.message.includes("`by`")) {
      throw error;
    }
    refused = true;
  }
  if (!refused) {
    throw new Error(`${command.kind} must reject an array displacement`);
  }
  if (
    session.serialize() !== beforeRejectedCommands ||
    session.canUndo() !== canUndoBeforeRejection ||
    session.canRedo() !== canRedoBeforeRejection
  ) {
    throw new Error(`${command.kind} rejection must leave the diagram and history unchanged`);
  }
}

if (session.redo() !== 2 || session.serialize() !== beforeUndo) {
  throw new Error("redo must restore the removal of shape 2");
}

const serialized = session.serialize();
const reopened = MonospaceSession.open(serialized);
if (reopened.canUndo()) {
  throw new Error("reopening serialized text must start with an empty history");
}
const sessionPicture = session.render({ x: 0, y: 0, width: 20, height: 8 });
if (sessionPicture.owners.length !== 8) {
  throw new Error(`expected 8 owners rows, got ${String(sessionPicture.owners.length)}`);
}

console.log(sessionPicture.text);
session.free();
reopened.free();

// #464 rules 1, 2 and 4: an untouched cell and a call with no id answer null at the
// JavaScript boundary, never undefined. typeof null is "object", which is what
// distinguishes the null promise from an absent property.
function assertNull(value: unknown, label: string): void {
  if (value !== null || typeof value !== "object") {
    throw new Error(`${label} must be null, got ${String(value)} (${typeof value})`);
  }
}

const statelessEmpty = renderDescription(
  { next_id: 1, shapes: [] },
  { x: 0, y: 0, width: 2, height: 2 },
);
assertNull(statelessEmpty.owners[0]?.[0], "renderDescription untouched cell");

const emptySession = MonospaceSession.open({ next_id: 1, shapes: [] });
assertNull(
  emptySession.render({ x: 0, y: 0, width: 2, height: 2 }).owners[0]?.[0],
  "session.render untouched cell",
);
assertInvalid(
  emptySession.perform({ kind: "move", id: 1, by: { dx: 0, dy: 0 } }),
  "shape 1",
  "perform on a missing figure",
);
assertNoop(emptySession.perform({ kind: "clear" }), "clear on an empty diagram");
assertNull(emptySession.undo(), "undo at the oldest position");
assertNull(emptySession.redo(), "redo at the newest position");

// #479 rules 1, 4, 8 and 10: the footprint surface, both stateless and session.
assertNull(emptySession.footprint(), "an empty session footprint");
assertNull(footprintDescription({ next_id: 1, shapes: [] }), "an empty stateless footprint");
emptySession.free();

// #478 rules 2–7 and 9: clear preserves the counter, reissues a freed ordinal,
// answers "whole" or null, restores canonical descriptions, and keeps numbering on reopen.
const clearSession = MonospaceSession.open({
  next_id: 1,
  shapes: [
    {
      kind: "box",
      id: 1,
      at: { x: 0, y: 0 },
      size: { width: 4, height: 3 },
      stroke: "light",
    },
  ],
});
assertApplied(clearSession.perform({ kind: "clear" }), "whole", "clear of a nonempty diagram");
if (clearSession.describe().next_id !== 1 || clearSession.describe().shapes.length !== 0) {
  throw new Error("clear must empty the diagram and preserve next_id");
}
if (
  clearSession.add({
    kind: "line",
    at: { x: 0, y: 0 },
    len: 5,
    orientation: "vertical",
    stroke: "light",
  }) !== 1
) {
  throw new Error("the first add after clear must issue the freed ordinal");
}
if (clearSession.undo() !== 1) {
  throw new Error("undo after the add must cross the add step");
}
if (clearSession.describe().next_id !== 1 || clearSession.describe().shapes.length !== 0) {
  throw new Error("undo must restore the cleared diagram");
}
const canUndoBeforeNoOp = clearSession.canUndo();
assertNoop(clearSession.perform({ kind: "clear" }), "clear of an empty diagram");
if (clearSession.canUndo() !== canUndoBeforeNoOp || !clearSession.canRedo()) {
  throw new Error("a no-op clear must leave canUndo and canRedo untouched");
}
if (clearSession.undo() !== "whole") {
  throw new Error("undo must cross the clear step");
}
if (
  clearSession.describe().shapes.length !== 1 ||
  clearSession.describe().shapes[0].kind !== "box"
) {
  throw new Error("undo must restore the original box");
}
if (clearSession.redo() !== "whole") {
  throw new Error("redo must cross the clear step");
}
if (clearSession.describe().shapes.length !== 0) {
  throw new Error("redo must empty the diagram again");
}
if (clearSession.redo() !== 1) {
  throw new Error("redo must restore the added line");
}
if (clearSession.describe().next_id !== 2 || clearSession.describe().shapes[0].kind !== "line") {
  throw new Error("redo must restore the added line and advanced counter");
}
clearSession.free();

// #478 rules 2, 4 and 9: canonical restoration with a hanging connector, reopening the
// cleared description, and discarding redo on a changing clear from behind the end.
const attachedSession = MonospaceSession.open({
  next_id: 3,
  shapes: [
    {
      kind: "box",
      id: 1,
      at: { x: 0, y: 0 },
      size: { width: 4, height: 3 },
      stroke: "light",
    },
    {
      kind: "connector",
      id: 2,
      from: {
        at: { kind: "reference", shape: 1, anchor: "right" },
        terminal: { kind: "arm" },
      },
      to: {
        at: { kind: "point", x: 9, y: 1 },
        leaving: "right",
        terminal: { kind: "arm" },
      },
      stroke: "light",
    },
  ],
});
const beforeClear = attachedSession.serialize();
assertApplied(attachedSession.perform({ kind: "clear" }), "whole", "clear of the attached example");
const clearedJson = attachedSession.serialize();
if (attachedSession.undo() !== "whole") {
  throw new Error('undo of clear must answer "whole"');
}
if (attachedSession.serialize() !== beforeClear) {
  throw new Error("undo of clear must restore the canonical description byte for byte");
}
if (attachedSession.redo() !== "whole") {
  throw new Error('redo of clear must answer "whole"');
}
assertNoop(attachedSession.perform({ kind: "clear" }), "a second clear on an empty diagram");
// Reopen the cleared description and confirm numbering continues from 3.
const reopenedCleared = MonospaceSession.open(clearedJson);
assertNoop(reopenedCleared.perform({ kind: "clear" }), "clear of a reopened empty diagram");
if (reopenedCleared.canUndo()) {
  throw new Error("clearing a fresh empty session must keep canUndo false");
}
if (
  reopenedCleared.add({
    kind: "box",
    at: { x: 0, y: 0 },
    size: { width: 4, height: 3 },
    stroke: "light",
  }) !== 3
) {
  throw new Error("reopening a cleared description must resume numbering at next_id");
}
reopenedCleared.free();
// Undo back to populated, make a move, undo it, then clear: redo must be discarded.
attachedSession.undo();
attachedSession.perform({ kind: "move", id: 1, by: { dx: 1, dy: 0 } });
attachedSession.undo();
if (!attachedSession.canRedo()) {
  throw new Error("undoing a move must leave redo available");
}
assertApplied(
  attachedSession.perform({ kind: "clear" }),
  "whole",
  "changing clear from behind the end",
);
if (attachedSession.canRedo()) {
  throw new Error("a changing clear from behind the end must discard redo");
}
attachedSession.free();

const negativeBox: Description = {
  next_id: 2,
  shapes: [
    {
      kind: "box",
      id: 1,
      at: { x: -4, y: -3 },
      size: { width: 4, height: 3 },
      stroke: "light",
    },
  ],
};
const negativeSession = MonospaceSession.open(negativeBox);
const negativeFootprint: Footprint | null = negativeSession.footprint();
if (
  negativeFootprint === null ||
  negativeFootprint.min.x !== -4 ||
  negativeFootprint.min.y !== -3 ||
  negativeFootprint.max.x !== -1 ||
  negativeFootprint.max.y !== -1
) {
  throw new Error(
    `expected footprint min (-4,-3) max (-1,-1), got ${JSON.stringify(negativeFootprint)}`,
  );
}
negativeSession.free();

const drawingSession = MonospaceSession.open(drawing);
const statelessDrawingFootprint = footprintDescription(drawing);
const sessionDrawingFootprint = drawingSession.footprint();
if (statelessDrawingFootprint === null || sessionDrawingFootprint === null) {
  throw new Error(
    `expected a non-null footprint for drawing on both surfaces, got ${JSON.stringify(statelessDrawingFootprint)} and ${JSON.stringify(sessionDrawingFootprint)}`,
  );
}
if (JSON.stringify(statelessDrawingFootprint) !== JSON.stringify(sessionDrawingFootprint)) {
  throw new Error(
    `stateless and session footprints disagree: ${JSON.stringify(statelessDrawingFootprint)} vs ${JSON.stringify(sessionDrawingFootprint)}`,
  );
}
drawingSession.free();

let refusedFootprint = false;
try {
  footprintDescription({ next_id: 0, shapes: [] });
} catch (error) {
  if (!(error instanceof Error) || !error.message.includes("`next_id`")) {
    throw error;
  }
  refusedFootprint = true;
}
if (!refusedFootprint) {
  throw new Error("footprintDescription must reject a zero next_id naming `next_id`");
}

// #473 rules 5–10: import merges retained figures, answers "whole", derives the
// appended tail, handles repeated source ids before omission, and rejects invalid
// envelopes or fields while preserving pending redo.
const importSession = MonospaceSession.open({
  next_id: 3,
  shapes: [
    {
      kind: "box",
      id: 1,
      at: { x: 0, y: 0 },
      size: { width: 8, height: 3 },
      stroke: "light",
      text: "Client",
    },
    {
      kind: "box",
      id: 2,
      at: { x: 10, y: 0 },
      size: { width: 8, height: 3 },
      stroke: "light",
      text: "Server",
    },
  ],
});
const beforeImportCount = importSession.describe().shapes.length;
const beforeImportJson = importSession.serialize();
const importSource: Description = {
  next_id: 9,
  shapes: [
    {
      kind: "box",
      id: 1,
      at: { x: 0, y: 0 },
      size: { width: 9, height: 3 },
      stroke: "light",
      text: "Database",
    },
    {
      kind: "connector",
      id: 2,
      from: {
        at: { kind: "reference", shape: 7, anchor: "right" },
        terminal: { kind: "arm" },
      },
      to: {
        at: { kind: "point", x: 20, y: 1 },
        leaving: "right",
        terminal: { kind: "arm" },
      },
      stroke: "light",
    },
    {
      kind: "box",
      id: 3,
      at: { x: 12, y: 0 },
      size: { width: 7, height: 3 },
      stroke: "light",
      text: "Cache",
    },
    {
      kind: "connector",
      id: 4,
      from: {
        at: { kind: "reference", shape: 1, anchor: "right" },
        terminal: { kind: "arm" },
      },
      to: {
        at: { kind: "reference", shape: 3, anchor: "left" },
        terminal: { kind: "arm" },
      },
      stroke: "light",
    },
  ],
};
assertApplied(
  importSession.perform({ kind: "import", diagram: importSource }),
  "whole",
  "changing import",
);
const afterImport = importSession.describe();
const appendedIds = afterImport.shapes.slice(beforeImportCount).map((s) => s.id);
if (afterImport.next_id !== 6 || JSON.stringify(appendedIds) !== JSON.stringify([3, 4, 5])) {
  throw new Error(
    `import must assign [3, 4, 5] and next_id 6, got ${JSON.stringify(appendedIds)} and ${afterImport.next_id}`,
  );
}
const afterImportJson = importSession.serialize();

// No-op imports right after a "whole" step still answer noop.
assertNoop(
  importSession.perform({ kind: "import", diagram: { next_id: 2, shapes: [] } }),
  "empty import after whole step",
);
assertNoop(
  importSession.perform({
    kind: "import",
    diagram: { next_id: 3, shapes: [importSource.shapes[1]] },
  }),
  "all-omitted import",
);

// Undo leaves redo pending; verify malformed imports throw naming the offending field
// and preserve both the snapshot and the pending redo result.
if (importSession.undo() !== "whole" || importSession.serialize() !== beforeImportJson) {
  throw new Error("undo of import must restore pre-import diagram");
}

class DescriptionBox {
  next_id = 1;
  shapes: Description["shapes"] = [];
}
const invalidImportCases: Array<[unknown, string]> = [
  ['{"next_id":1,"shapes":[]}', "`diagram`"],
  [[], "`diagram`"],
  [[1, []], "`diagram`"],
  [null, "`diagram`"],
  [new DescriptionBox(), "`diagram`"],
  [{ next_id: 0, shapes: [] }, "`next_id`"],
];
for (const [badDiagram, fieldName] of invalidImportCases) {
  let threw = false;
  try {
    importSession.perform({ kind: "import", diagram: badDiagram as Description });
  } catch (error) {
    if (!(error instanceof Error) || !error.message.includes(fieldName)) {
      throw new Error(
        `expected error naming ${fieldName}, got ${error instanceof Error ? error.message : String(error)}`,
      );
    }
    threw = true;
  }
  if (!threw) {
    throw new Error(`import must reject invalid diagram naming ${fieldName}`);
  }
  if (importSession.serialize() !== beforeImportJson || !importSession.canRedo()) {
    throw new Error("rejected import must preserve session snapshot and pending redo");
  }
}
if (importSession.redo() !== "whole" || importSession.serialize() !== afterImportJson) {
  throw new Error("redo after rejected imports must still restore post-import diagram");
}
importSession.free();

// Rule 8: repeated source id whose last entry replaces a broken connector survives rule 3.
const repeatedImportSession = MonospaceSession.open({ next_id: 1, shapes: [] });
const repeatedAnswer = repeatedImportSession.perform({
  kind: "import",
  diagram: {
    next_id: 3,
    shapes: [
      {
        kind: "connector",
        id: 1,
        from: {
          at: { kind: "reference", shape: 99, anchor: "right" },
          terminal: { kind: "arm" },
        },
        to: {
          at: { kind: "point", x: 8, y: 1 },
          leaving: "right",
          terminal: { kind: "arm" },
        },
        stroke: "light",
      },
      {
        kind: "box",
        id: 2,
        at: { x: 0, y: 0 },
        size: { width: 4, height: 3 },
        stroke: "light",
      },
      {
        kind: "connector",
        id: 1,
        from: {
          at: { kind: "reference", shape: 2, anchor: "right" },
          terminal: { kind: "arm" },
        },
        to: {
          at: { kind: "point", x: 8, y: 1 },
          leaving: "right",
          terminal: { kind: "arm" },
        },
        stroke: "light",
      },
    ],
  },
});
assertApplied(repeatedAnswer, "whole", "repeated source id import");
if (repeatedImportSession.describe().shapes.length !== 2) {
  throw new Error("repeated source id replacement must apply before rule 3 omission");
}
repeatedImportSession.free();

// #493 and #491: resolved geometry on both surfaces, the typed outcomes of
// `perform` and `preview`, `setEndpointPoint`, and the atomic `batch`.
const geometrySession = MonospaceSession.open({
  next_id: 4,
  shapes: [
    {
      kind: "box",
      id: 1,
      at: { x: 0, y: 0 },
      size: { width: 4, height: 3 },
      stroke: "light",
    },
    {
      kind: "connector",
      id: 2,
      from: {
        at: { kind: "reference", shape: 1, anchor: "right" },
        terminal: { kind: "arm" },
      },
      to: {
        at: { kind: "point", x: 9, y: 1 },
        leaving: "left",
        terminal: { kind: "arm" },
      },
      stroke: "light",
    },
    {
      kind: "line",
      id: 3,
      at: { x: 6, y: 0 },
      len: 3,
      orientation: "vertical",
      stroke: "light",
    },
  ],
});
const descriptionGeometry: ShapeGeometry[] = geometryDescription(geometrySession.describe());
const sessionGeometry: ShapeGeometry[] = geometrySession.geometry();
if (JSON.stringify(descriptionGeometry) !== JSON.stringify(sessionGeometry)) {
  throw new Error(
    `geometryDescription and session.geometry disagree: ${JSON.stringify(descriptionGeometry)} vs ${JSON.stringify(sessionGeometry)}`,
  );
}
const boxGeometry = sessionGeometry[0];
if (boxGeometry?.kind !== "box") {
  throw new Error("the first figure must be a box geometry");
}
if (JSON.stringify(boxGeometry.bounds) !== JSON.stringify({ x: 0, y: 0, width: 4, height: 3 })) {
  throw new Error(`the box bounds are wrong: ${JSON.stringify(boxGeometry.bounds)}`);
}
if (boxGeometry.anchors.map((anchor) => anchor.anchor).join(",") !== "top,right,bottom,left") {
  throw new Error(`the anchors are out of canonical order: ${JSON.stringify(boxGeometry.anchors)}`);
}
const connectorGeometry = sessionGeometry[1];
if (
  connectorGeometry?.kind !== "connector" ||
  connectorGeometry.from === null ||
  connectorGeometry.to === null
) {
  throw new Error(`the connector geometry is wrong: ${JSON.stringify(connectorGeometry)}`);
}
assertNull(connectorGeometry.to.anchorCell, "a free point endpoint's anchorCell");
if (
  connectorGeometry.from.anchorCell === null ||
  connectorGeometry.from.anchorCell.x !== 3 ||
  connectorGeometry.from.anchorCell.y !== 1
) {
  throw new Error(
    `the attached endpoint's anchorCell is wrong: ${JSON.stringify(connectorGeometry.from)}`,
  );
}

// A connector referencing a missing figure resolves its broken endpoint to `null`
// across serde_wasm_bindgen on both geometry surfaces.
const unresolvedDescription: Description = {
  next_id: 3,
  shapes: [
    {
      kind: "connector",
      id: 1,
      from: {
        at: { kind: "reference", shape: 99, anchor: "right" },
        terminal: { kind: "arm" },
      },
      to: { at: { kind: "point", x: 4, y: 1 }, leaving: "left", terminal: { kind: "arm" } },
      stroke: "light",
    },
    {
      kind: "connector",
      id: 2,
      from: { at: { kind: "point", x: 0, y: 1 }, leaving: "right", terminal: { kind: "arm" } },
      to: {
        at: { kind: "reference", shape: 98, anchor: "left" },
        terminal: { kind: "arm" },
      },
      stroke: "light",
    },
  ],
};
const unresolvedStatelessGeometry: ShapeGeometry[] = geometryDescription(unresolvedDescription);
const unresolvedSession = MonospaceSession.open(unresolvedDescription);
const unresolvedSessionGeometry: ShapeGeometry[] = unresolvedSession.geometry();
for (const surface of [
  { label: "geometryDescription", geometry: unresolvedStatelessGeometry },
  { label: "session.geometry", geometry: unresolvedSessionGeometry },
]) {
  const missingFrom = surface.geometry[0];
  const missingTo = surface.geometry[1];
  if (missingFrom?.kind !== "connector" || missingTo?.kind !== "connector") {
    throw new Error(`${surface.label} must answer connector geometry`);
  }
  assertNull(missingFrom.from, `${surface.label} unresolved from endpoint`);
  assertNull(missingTo.to, `${surface.label} unresolved to endpoint`);
  if (missingFrom.to === null || missingTo.from === null) {
    throw new Error(`${surface.label} must resolve the point endpoints`);
  }
}
unresolvedSession.free();

// `preview` simulates without touching the session, its history or pending redo.
const previewBefore = geometrySession.serialize();
const previewWindow = { x: 0, y: 0, width: 12, height: 4 };
const previewMove: PreviewResult = geometrySession.preview(
  { kind: "move", id: 1, by: { dx: 1, dy: 0 } },
  previewWindow,
);
assertApplied(previewMove, 1, "preview of a move");
if (previewMove.kind === "applied") {
  if (previewMove.geometry[0]?.kind !== "box" || previewMove.geometry[0].bounds.x !== 1) {
    throw new Error("preview geometry must describe the diagram the command would leave");
  }
  if (previewMove.picture.owners.length !== 4) {
    throw new Error("preview picture must cover the requested window");
  }
}
if (
  geometrySession.serialize() !== previewBefore ||
  geometrySession.canUndo() ||
  geometrySession.canRedo()
) {
  throw new Error("preview must not change the diagram or history");
}
assertNoop(
  geometrySession.preview({ kind: "move", id: 1, by: { dx: 0, dy: 0 } }, previewWindow),
  "preview of a no-op move",
);
assertInvalid(
  geometrySession.preview({ kind: "move", id: 99, by: { dx: 1, dy: 0 } }, previewWindow),
  "shape 99",
  "preview of a missing figure",
);

// `preview` also preserves a pending redo step, and a malformed window throws naming
// the field without changing the session or its redo stack.
assertApplied(
  geometrySession.perform({ kind: "move", id: 1, by: { dx: 1, dy: 0 } }),
  1,
  "move before preview with pending redo",
);
if (geometrySession.undo() !== 1 || !geometrySession.canRedo()) {
  throw new Error("undo must leave a pending redo step for preview");
}
const previewRedoBefore = geometrySession.serialize();
const previewRedoUndo = geometrySession.canUndo();
assertApplied(
  geometrySession.preview({ kind: "clear" }, previewWindow),
  "whole",
  "preview with pending redo",
);
if (
  geometrySession.serialize() !== previewRedoBefore ||
  geometrySession.canUndo() !== previewRedoUndo ||
  !geometrySession.canRedo()
) {
  throw new Error("preview must keep a pending redo step and the session unchanged");
}
let refusedPreviewWindow = false;
try {
  geometrySession.preview({ kind: "clear" }, { x: 0, y: 0, width: -1, height: 4 });
} catch (error) {
  if (!(error instanceof Error) || !error.message.includes("`width`")) {
    throw error;
  }
  refusedPreviewWindow = true;
}
if (!refusedPreviewWindow) {
  throw new Error("preview must refuse a malformed window naming `width`");
}
if (
  geometrySession.serialize() !== previewRedoBefore ||
  geometrySession.canUndo() !== previewRedoUndo ||
  !geometrySession.canRedo()
) {
  throw new Error("a refused preview window must leave the session and redo stack unchanged");
}

// `setEndpointPoint` moves a connector end to a free point in one step.
const pointSession = MonospaceSession.open({
  next_id: 3,
  shapes: [
    { kind: "box", id: 1, at: { x: 0, y: 0 }, size: { width: 4, height: 3 }, stroke: "light" },
    {
      kind: "connector",
      id: 2,
      from: {
        at: { kind: "reference", shape: 1, anchor: "right" },
        terminal: { kind: "arm" },
      },
      to: {
        at: { kind: "point", x: 9, y: 1 },
        leaving: "left",
        terminal: { kind: "arm" },
      },
      stroke: "light",
    },
  ],
});
assertApplied(
  pointSession.perform({ kind: "setEndpointPoint", id: 2, end: "from", at: { x: 7, y: 2 } }),
  2,
  "setEndpointPoint on an attached endpoint",
);
assertNoop(
  pointSession.perform({ kind: "setEndpointPoint", id: 2, end: "from", at: { x: 7, y: 2 } }),
  "setEndpointPoint on the same point",
);
if (pointSession.undo() !== 2) {
  throw new Error("undo of setEndpointPoint must answer the connector id");
}
pointSession.free();

// `batch` is one atomic step and reports the shared scope of its changes.
const batchSession = MonospaceSession.open({
  next_id: 3,
  shapes: [
    { kind: "box", id: 1, at: { x: 0, y: 0 }, size: { width: 4, height: 3 }, stroke: "light" },
    { kind: "box", id: 2, at: { x: 8, y: 0 }, size: { width: 4, height: 3 }, stroke: "light" },
  ],
});
assertApplied(
  batchSession.perform({
    kind: "batch",
    commands: [
      { kind: "move", id: 2, by: { dx: 1, dy: 0 } },
      { kind: "resize", id: 2, by: { dx: 1, dy: 1 } },
    ],
  }),
  2,
  "batch touching one figure",
);
assertApplied(
  batchSession.perform({
    kind: "batch",
    commands: [
      { kind: "move", id: 1, by: { dx: 0, dy: 2 } },
      { kind: "move", id: 2, by: { dx: 0, dy: 2 } },
    ],
  }),
  "whole",
  "batch touching two figures",
);
const beforeInvalidBatch = batchSession.serialize();
assertInvalid(
  batchSession.perform({
    kind: "batch",
    commands: [
      { kind: "move", id: 1, by: { dx: 1, dy: 0 } },
      { kind: "move", id: 99, by: { dx: 1, dy: 0 } },
    ],
  }),
  "shape 99",
  "batch with a failing step",
);
if (batchSession.serialize() !== beforeInvalidBatch) {
  throw new Error("a failing batch must roll back every earlier step");
}
assertNoop(batchSession.perform({ kind: "batch", commands: [] }), "empty batch");

// A nested non-plain `import.diagram` is refused at the wire boundary before any step
// in the batch runs, leaving the session and its history untouched.
const beforeNestedImport = batchSession.serialize();
const nestedImportUndo = batchSession.canUndo();
const nestedImportRedo = batchSession.canRedo();
const nestedNonPlainImport = {
  kind: "batch",
  commands: [{ kind: "clear" }, { kind: "import", diagram: new DescriptionBox() }],
} as unknown as Command;
let refusedNestedNonPlainImport = false;
try {
  batchSession.perform(nestedNonPlainImport);
} catch (error) {
  if (!(error instanceof Error) || !error.message.includes("`diagram`")) {
    throw error;
  }
  refusedNestedNonPlainImport = true;
}
if (!refusedNestedNonPlainImport) {
  throw new Error("a nested non-plain import diagram must throw a wire Error");
}
if (
  batchSession.serialize() !== beforeNestedImport ||
  batchSession.canUndo() !== nestedImportUndo ||
  batchSession.canRedo() !== nestedImportRedo
) {
  throw new Error("a refused nested non-plain import must leave the session and history unchanged");
}

// A batch nine levels deep parses at the wire and is `invalid` in the domain; one
// level past the wire limit throws an Error instead of exhausting the stack.
function nestedClear(depth: number): Command {
  let command: Command = { kind: "clear" };
  for (let level = 0; level < depth; level += 1) {
    command = { kind: "batch", commands: [command] };
  }
  return command;
}
assertInvalid(
  batchSession.perform(nestedClear(9)),
  "batch nesting exceeds 8 levels",
  "batch nine levels deep",
);
let refusedDeepBatch = false;
try {
  batchSession.perform(nestedClear(65));
} catch (error) {
  if (!(error instanceof Error) || !error.message.includes("wire limit")) {
    throw error;
  }
  refusedDeepBatch = true;
}
if (!refusedDeepBatch) {
  throw new Error("a batch 65 levels deep must throw a wire Error");
}
batchSession.free();
geometrySession.free();
