import test from "node:test";
import assert from "node:assert/strict";
import { EditorState } from "@codemirror/state";
import { decodeSymbols, showSymbols, symbolField, visibleSymbols } from "../src/semantic-tokens.js";

function stateFor(doc, data) {
  return EditorState.create({doc, extensions: symbolField}).update({effects: showSymbols.of(data)}).state;
}

function labels(state, visibleRanges = [{from: 0, to: state.doc.length}]) {
  const found = [];
  visibleSymbols({state, visibleRanges}).between(0, state.doc.length, (from, to, mark) => {
    found.push([state.sliceDoc(from, to), mark.spec.class]);
  });
  return found;
}

test("compiler token deltas map to CodeMirror across Unicode and CRLF", () => {
  const state = stateFor("fn main() {\r\n/* 🌱 */ let x = 1; print(x);\r\n}",
    [0,3,4,0,1, 1,13,1,2,3, 0,7,5,0,8, 0,6,1,2,2]);
  assert.deepEqual(labels(state), [
    ["main","uc-symbol uc-function uc-declaration"],
    ["x","uc-symbol uc-variable uc-declaration uc-readonly"],
    ["print","uc-symbol uc-function uc-builtin"],
    ["x","uc-symbol uc-variable uc-readonly"],
  ]);
});

test("target changes replace symbol roles and edits clear them immediately", () => {
  const state = stateFor("x", [0,0,1,1,2]);
  assert.match(labels(state)[0][1], /uc-parameter/);
  const next = state.update({effects: showSymbols.of([0,0,1,2,4])}).state;
  assert.match(labels(next)[0][1], /uc-write/);
  assert.deepEqual(labels(next.update({changes:{from:0, insert:" "}}).state), []);
  assert.deepEqual(labels(next.update({effects: showSymbols.of(undefined)}).state), []);
});

test("folded regions and large offscreen sections produce no marks", () => {
  const data = [0,0,1,2,0];
  for (let i = 1; i < 20000; i++) data.push(1,0,1,2,0);
  const state = stateFor("x\n".repeat(20000), data);
  assert.equal(labels(state, [{from:0,to:1},{from:39996,to:40000}]).length, 3);
});

test("malformed and out-of-document deltas never mark unrelated text", () => {
  for (const data of [[-1,0,1,0,0], [0,0,1,0], [0,0,2,0,0, 0,1,1,0,0], [0,0,1,3,0]]) {
    assert.equal(decodeSymbols(data).length, 0);
  }
  assert.deepEqual(labels(stateFor("x", [0,0,4,2,1, 8,0,1,1,0])), []);
});
