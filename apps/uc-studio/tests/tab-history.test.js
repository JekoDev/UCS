import assert from "node:assert/strict";
import test from "node:test";
import { EditorState, EditorSelection } from "@codemirror/state";
import { codeFolding, foldEffect, foldedRanges } from "@codemirror/language";
import { history, undo, redo, undoDepth, redoDepth } from "@codemirror/commands";
import { SourceDocument } from "../src/source-document.js";
import { bindSourceView, rememberSourceView, resumeSource } from "../src/tab-history.js";

function open(source) {
  const tab = resumeSource(source);
  const view = {
    state: EditorState.create({doc:tab.doc, selection:tab.selection,
      extensions:[tab.extension, history(), codeFolding(), EditorState.allowMultipleSelections.of(true)]}),
    scrollSnapshot: () => "scroll",
    restored: tab.scrollTo,
    dispatch(transaction) {
      view.state = transaction.state;
      if (transaction.docChanged) {
        source.text = view.state.doc;
        bindSourceView(view, source);
      }
    },
  };
  bindSourceView(view, source);
  return view;
}

function append(view, insert) {
  view.dispatch(view.state.update({changes:{from:view.state.doc.length, insert}, userEvent:"input.type"}));
}

test("tabs restore independent selections, undo, redo and scroll without grouping across switches", () => {
  const a = new SourceDocument("a.uc", "🐾");
  const b = new SourceDocument("b.uc", "b");
  let view = open(a);
  append(view, "1");
  const selection = EditorSelection.create([EditorSelection.cursor(0), EditorSelection.cursor(3)], 1);
  view.dispatch(view.state.update({selection}));
  rememberSourceView(view);
  view = open(b);
  append(view, "!");
  rememberSourceView(view);
  view = open(a);
  assert.ok(view.state.selection.eq(selection));
  assert.equal(view.restored, "scroll");
  append(view, "2");
  assert.equal(undoDepth(view.state), 2);
  assert.ok(undo(view));
  assert.equal(a.text, "🐾1");
  rememberSourceView(view);
  view = open(b);
  assert.ok(undo(view));
  assert.equal(b.text, "b");
  rememberSourceView(view);
  view = open(a);
  assert.equal(redoDepth(view.state), 1);
  assert.ok(redo(view));
  assert.equal(a.text, "🐾12");
});

test("folds follow edits across switches and open when navigating inside", () => {
  const source = new SourceDocument("a.uc", "fn a() {\n  print(1);\n}");
  let view = open(source);
  view.dispatch(view.state.update({effects:foldEffect.of({from:8, to:source.text.length-1})}));
  view.dispatch(view.state.update({changes:{from:0, insert:"//\n"}}));
  rememberSourceView(view);
  view = open(source);
  assert.equal(foldedRanges(view.state).iter().from, 11);
  view.dispatch(view.state.update({selection:{anchor:13}}));
  assert.equal(foldedRanges(view.state).size, 0);
  rememberSourceView(view);
  assert.equal(foldedRanges(open(source).state).size, 0);
});

test("replacement during or after deactivation invalidates old history even for equal-length edits", () => {
  for (const before of [true,false]) {
    const source = new SourceDocument("a.uc", "old");
    const view = open(source);
    append(view, "!");
    if (before) source.text = "new!";
    rememberSourceView(view);
    if (!before) source.text = "new!";
    const fresh = open(source);
    assert.equal(fresh.state.doc.toString(), "new!");
    assert.equal(fresh.restored, undefined);
    assert.equal(undoDepth(fresh.state), 0);
    assert.equal(undoDepth(open(new SourceDocument("a.uc", "old!")).state), 0);
  }
});
