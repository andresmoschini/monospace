import { readFileSync } from "node:fs";

import { JSDOM } from "jsdom";

const dom = new JSDOM("<!doctype html><html><body></body></html>");
globalThis.window = dom.window;
globalThis.document = dom.window.document;
Object.defineProperty(globalThis, "navigator", {
  value: dom.window.navigator,
  configurable: true,
});
globalThis.DOMParser = dom.window.DOMParser;
globalThis.Element = dom.window.Element;
globalThis.HTMLElement = dom.window.HTMLElement;
globalThis.XMLSerializer = dom.window.XMLSerializer;

const { default: mermaid } = await import("mermaid");

const blocks = JSON.parse(readFileSync(0, "utf8"));
const results = [];

for (const block of blocks) {
  try {
    const parsed = await mermaid.parse(block.code);
    results.push({
      path: block.path,
      line: block.line,
      ok: true,
      diagramType: parsed.diagramType,
    });
  } catch (error) {
    results.push({
      path: block.path,
      line: block.line,
      ok: false,
      error: String(error?.message ?? error).split("\n")[0],
    });
  }
}

process.stdout.write(JSON.stringify(results));
