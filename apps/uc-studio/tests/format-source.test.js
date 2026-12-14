import test from "node:test";
import assert from "node:assert/strict";
import { EditorState } from "@codemirror/state";
import { history, undo } from "@codemirror/commands";
import { applyFormatting } from "../src/format-source.js";

const doc = '// 🌱\nfn main(){print("Hello from UC xD");}';
const edits = [doc.indexOf("{"), doc.indexOf("print"), doc.indexOf("}")].map((from, i) =>
  ({ from, to: from, insert: [" ", "\n    ", "\n"][i] }));

function editor(readOnly = false) {
  const view = {
    state: EditorState.create({ doc, selection: { anchor: doc.indexOf("xD") },
      extensions: [history(), EditorState.readOnly.of(readOnly)] }),
    dispatch(change) { view.state = change.state ?? view.state.update(change).state; },
  };
  return view;
}

test("format keeps Unicode, string and cursor, with one undo step", () => {
  const view = editor();
  assert.ok(applyFormatting(view, view.state.doc, edits));
  const text = view.state.doc.toString();
  assert.equal(text, '// 🌱\nfn main() {\n    print("Hello from UC xD");\n}');
  assert.equal(view.state.selection.main.head, text.indexOf("xD"));
  assert.ok(undo(view));
  assert.equal(view.state.doc.toString(), doc);
  assert.equal(undo(view), false);
});

test("format ignores stale results and read-only previews", () => {
  const view = editor();
  const preview = editor(true);
  assert.equal(applyFormatting(preview, preview.state.doc, edits), false);
  const old = view.state.doc;
  view.dispatch({ changes: { from: doc.length, insert: " " } });
  assert.equal(applyFormatting(view, old, edits), false);
  assert.equal(view.state.doc.toString(), doc + " ");
});

test("invalid or unordered formatting changes abort the entire transaction", () => {
  const view = editor();
  for (const bad of [edits[0], { from: 0, to: 2, insert: "" },
    { from: doc.length, to: doc.length + 1, insert: "" },
    { from: doc.length, to: doc.length, insert: "x" },
    { from: doc.indexOf("xD"), to: doc.indexOf("xD") + 2, insert: "" }]) {
    assert.throws(() => applyFormatting(view, view.state.doc, [edits[1], bad]), /Invalid/);
    assert.equal(view.state.doc.toString(), doc);
  }
});
