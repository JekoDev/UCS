import test from "node:test";
import assert from "node:assert/strict";
import { EditorState } from "@codemirror/state";
import { history, undo } from "@codemirror/commands";
import { prepareFix } from "../src/quick-fix.js";

const line = '  print("🌱")';
const doc = "fn main() {\n" + line + " // keep\n}";
const start = {line: 1, character: line.length};
const action = {edit: {newText: ";", range: {start, end: start}}};

function editor() {
  const view = {
    state: EditorState.create({doc, extensions: [history()]}),
    dispatch: change => { view.state = change.state ?? view.state.update(change).state; },
  };
  return view;
}

test("preview does not mutate the source and the selected insertion can be undone", () => {
  const view = editor();
  const fix = prepareFix(view.state, action);
  assert.equal(fix.before, line);
  assert.equal(fix.after, " // keep");
  assert.equal(view.state.doc.toString(), doc);
  assert.ok(fix.apply(view));
  assert.equal(view.state.doc.toString(), doc.replace(" //", "; //"));
  assert.equal(view.state.selection.main.head, view.state.doc.line(2).from + line.length + 1);
  assert.ok(undo(view));
  assert.equal(view.state.doc.toString(), doc);
});

test("a stale quick fix cannot change the new buffer", () => {
  const view = editor();
  const fix = prepareFix(view.state, action);
  view.dispatch({changes: {from: 0, insert: "\n"}});
  assert.equal(fix.apply(view), false);
  assert.equal(view.state.doc.toString(), "\n" + doc);
});

test("ignore edits outside the line, replacements, unsupported text and read-only previews", () => {
  const {state} = editor();
  const bad = {line: 1, character: 1000};
  assert.equal(prepareFix(state, {edit:{newText:";", range:{start:bad,end:bad}}}), null);
  assert.equal(prepareFix(state, {edit:{newText:";", range:{start,end:{line:2,character:0}}}}), null);
  assert.equal(prepareFix(state, {edit:{...action.edit,newText:"; print(1);"}}), null);
  assert.equal(prepareFix(EditorState.create({doc, extensions:[EditorState.readOnly.of(true)]}), action), null);
});
