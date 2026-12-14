import assert from "node:assert/strict";
import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";

// Headless EditorState has no view worker to publish a partial initial parse.
// Complete it before testing features that consume the published syntax tree.
export function parsedState(state) {
  assert.ok(ensureSyntaxTree(state, state.doc.length, 1000));
  const ready = state.update({}).state;
  assert.equal(syntaxTree(ready).length, state.doc.length);
  return ready;
}
