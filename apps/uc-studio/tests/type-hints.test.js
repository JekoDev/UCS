import test from "node:test";
import assert from "node:assert/strict";
import { EditorState } from "@codemirror/state";
import { showTypes, typeHints } from "../src/type-hints.js";

const text = "fn main() {\n/* 🌱 */ let a = [1, 2];\n}";
const hint = {line: 1, character: 14, type: "Array<Int>"};
function annotated(hints = [hint]) {
  const state = EditorState.create({doc: text, extensions: [typeHints]});
  return state.update({effects: showTypes.of(hints)}).state;
}

test("type hints use UTF-16 offsets without changing source or selection", () => {
  const state = annotated();
  const iter = state.field(typeHints).iter();
  assert.equal(iter.from, text.indexOf("a =") + 1);
  assert.equal(iter.value.spec.widget.type, "Array<Int>");
  assert.equal(state.doc.toString(), text);
  assert.equal(state.selection.main.head, 0);
});

test("selection preserves hints, while source changes immediately invalidate them", () => {
  const state = annotated().update({selection: {anchor: 4}}).state;
  assert.equal(state.field(typeHints).size, 1);
  const edited = state.update({changes: {from: 0, insert: "// x\n"}}).state;
  assert.equal(edited.field(typeHints).size, 0);
});

test("target changes replace decorations and invalid positions are ignored", () => {
  const state = annotated([hint, {...hint, line: 42}, {...hint, character: -1}]);
  assert.equal(state.field(typeHints).size, 1);
  const next = state.update({effects: showTypes.of([{...hint, type: "Bool"}])}).state;
  assert.equal(next.field(typeHints).iter().value.spec.widget.type, "Bool");
  assert.equal(next.update({effects: showTypes.of([])}).state.field(typeHints).size, 0);
});
