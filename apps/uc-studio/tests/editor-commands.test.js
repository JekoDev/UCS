import assert from "node:assert/strict";
import test from "node:test";
import { Compartment, EditorSelection, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { foldable, getIndentation, indentUnit } from "@codemirror/language";
import { parsedState } from "./parsed-state.js";
import { deleteCharBackward } from "@codemirror/commands";
import { editorAccess, multipleCursors, ucLanguage } from "../src/uc-language.js";

function source(doc) {
  const state = EditorState.create({ doc, extensions: [ucLanguage, indentUnit.of("    ")] });
  return parsedState(state);
}

test("UC folds keep delimiters and skip single-line and unfinished blocks", () => {
  const state = source([
    "fn main() {", "    /* first", "       last */", "    let a = [", "        1, 2", "    ];",
    "    if (true) {", "        print(a[0]);", "    }", "    if (false) { print(2); }", "}",
  ].join("\n"));
  function fold(state, n) {
    const line = state.doc.line(n);
    return foldable(state, line.from, line.to);
  }
  for (const [number, open, close] of [[1, "{", "}"], [2, "/*", "*/"], [4, "[", "]"], [7, "{", "}"]]) {
    const range = fold(state, number);
    assert.ok(range, "Expected a fold on line " + number);
    const { from, to } = range;
    assert.equal(state.sliceDoc(from - open.length, from), open);
    assert.equal(state.sliceDoc(to, to + close.length), close);
  }
  assert.equal(fold(state, 10), null);
  assert.equal(fold(source("fn main() {\n    print(1);"), 1), null);
});

test("UC indentation follows nested blocks and array closers", () => {
  const state = source("fn main() {\n    if (true) {\n        let values = [\n            1\n        ];\n    }\n}");
  for (const [n, expected] of [[2, 4], [3, 8], [4, 12], [5, 8], [6, 4], [7, 0]]) {
    assert.equal(getIndentation(state, state.doc.line(n).from), expected, "line " + n);
  }
});

test("multiple cursors apply one edit to each selected range", () => {
  const state = EditorState.create({
    doc: "a\nb",
    extensions: [multipleCursors],
    selection: EditorSelection.create([EditorSelection.cursor(1), EditorSelection.cursor(3)]),
  });
  const edited = state.update(state.replaceSelection("!")).state;
  assert.equal(edited.doc.toString(), "a!\nb!");
  assert.equal(edited.selection.ranges.length, 2);
});

test("read-only editor blocks keyboard commands and allows re-enabling", () => {
  const access = new Compartment();
  const state = EditorState.create({ doc: "abc", selection: { anchor: 3 }, extensions: access.of(editorAccess(false)) });
  assert.equal(state.facet(EditorView.editable), false);
  assert.equal(deleteCharBackward({ state, dispatch: () => assert.fail("read-only edit") }), false);
  const writable = state.update({ effects: access.reconfigure(editorAccess(true)) }).state;
  assert.equal(writable.readOnly, false);
  assert.equal(writable.facet(EditorView.editable), true);
});
