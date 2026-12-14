import test from "node:test";
import assert from "node:assert/strict";
import { EditorState } from "@codemirror/state";
import { history, undo } from "@codemirror/commands";
import { Chunk } from "@codemirror/merge";
import { restoreChunk } from "../src/compare.js";

function pair(before, after, readOnly = false) {
  const saved = EditorState.create({doc: before}).doc;
  const view = {
    state: EditorState.create({doc: after, extensions: [history(), EditorState.readOnly.of(readOnly)]}),
    dispatch(spec) { view.state = spec.state ?? view.state.update(spec).state; },
  };
  const original = view.state.doc;
  return { view, saved, original, chunks: Chunk.build(saved, original) };
}

test("compare and undo the UC xD edit after Unicode and Windows newlines", () => {
  const before = '// 🌱\r\nfn main() {\r\n    print("Hello from UC");\r\n}';
  const { view, saved, original, chunks } = pair(before, before.replace("from UC", "from UC xD"));
  assert.equal(chunks.length, 1);
  assert.ok(restoreChunk(view, original, saved, chunks[0]));
  assert.ok(view.state.doc.eq(saved));
  assert.ok(undo(view));
  assert.ok(view.state.doc.eq(original));
});

test("restoring one change preserves independent unsaved edits", () => {
  const { view, saved, original, chunks } = pair("one\na\nb\nc\ntwo", "first\na\nb\nc\nlast");
  assert.equal(chunks.length, 2);
  assert.ok(restoreChunk(view, original, saved, chunks[1]));
  assert.equal(view.state.doc.toString(), "first\na\nb\nc\ntwo");
  assert.equal(restoreChunk(view, original, saved, chunks[0]), false);
});

test("added, removed and final lines restore exactly, including the final newline", () => {
  for (const [a,b] of [["", "🌱"], ["first\n", ""], ["one\ntwo", "one"], ["a\nb", "a\nb\n"], ["x\na", "a"]]) {
    const {view, saved, original, chunks} = pair(a,b);
    assert.ok(restoreChunk(view, original, saved, chunks[0]));
    assert.ok(view.state.doc.eq(saved));
  }
});

test("generated comparisons reject edits even with a valid change", () => {
  const { view, saved, original, chunks } = pair("old", "new", true);
  assert.equal(restoreChunk(view, original, saved, chunks[0]), false);
  assert.equal(view.state.doc, original);
});
