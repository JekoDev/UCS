import test from "node:test";
import assert from "node:assert/strict";
import { Text } from "@codemirror/state";
import { lineAtRatio, mapHeight, sampleRows, visibleBand } from "../src/minimap.js";

test("map positions clamp beyond both ends during pointer capture", () => {
  assert.equal(lineAtRatio(-1, 123), 1);
  assert.equal(lineAtRatio(0.5, 123), 62);
  assert.equal(lineAtRatio(1.1, 123), 123);
  assert.equal(lineAtRatio(1, 1), 1);
});

test("viewport band stays inside the map for small and very large files", () => {
  assert.equal(mapHeight(3, 500), 12);
  assert.deepEqual(visibleBand(1, 3, 3, 12), { top: 0, size: 12 });
  assert.deepEqual(visibleBand(21, 30, 100, 500), { top: 100, size: 50 });
  assert.deepEqual(visibleBand(99991, 100000, 100000, 500), { top: 496, size: 4 });
});

test("large document sampling preserves endpoints and bounds reads", () => {
  const doc = Text.of(["start", ...Array(99998).fill("a".repeat(120)), "end"]);
  let reads = 0;
  const rows = sampleRows({
    lines: doc.lines,
    line(number) { reads++; return doc.line(number); },
    sliceString(from, to) {
      assert.ok(to - from <= 88);
      return doc.sliceString(from, to);
    },
  }, 2160);
  assert.equal(reads, 720);
  assert.equal(rows[0], "start");
  assert.equal(rows.at(-1), "end");
  assert.equal(rows[1].length, 88);
});

test("sampling follows edits, empty lines and indentation", () => {
  const doc = Text.of(["", "\tfn main() {", "}"]);
  assert.deepEqual(sampleRows(doc, 200), ["", "    fn main() {", "}"]);
  assert.deepEqual(sampleRows(doc.replace(0, 1, Text.empty), 200), ["    fn main() {", "}"]);
  assert.deepEqual(sampleRows(Text.empty, 200), [""]);
});
