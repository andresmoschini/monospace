/**
 * The slice's example: a drawing specified as a typed object, rendered — no string,
 * no session.
 *
 * This file is typechecked against the hand-written facade (`index.d.ts`) in the
 * building stage. Executing it against the built module without a browser is the
 * distribution stage's smoke test (#455) to settle; until then this example is
 * checked, not run, and says so rather than claiming otherwise.
 */
import { renderDescription } from "./index.js";
import type { Description } from "./index.js";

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
