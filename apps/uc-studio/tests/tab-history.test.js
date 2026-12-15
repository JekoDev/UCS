import assert from "node:assert/strict";
import test from "node:test";
import { EditorState, EditorSelection } from "@codemirror/state";
import { codeFolding, foldEffect, foldedRanges } from "@codemirror/language";
import { history, undo, redo, undoDepth, redoDepth } from "@codemirror/commands";
import { SourceDocument } from "../src/source-document.js";
import { ClosedTabs, bindSourceView, rememberSourceView, resumeSource } from "../src/tab-history.js";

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

test("reopening a clean source restores selection and redo on a fresh document", () => {
  const tabs = new ClosedTabs();
  const entry = new SourceDocument("main.uc","hello");
  let view = open(entry);
  view.dispatch(view.state.update({selection:{anchor:2}}));
  append(view, "!");
  assert.ok(undo(view));
  rememberSourceView(view);
  tabs.remember(entry);
  const reopened = tabs.restore(new SourceDocument(entry.path,"hello"));
  assert.notEqual(reopened,entry);
  assert.equal(reopened.historyId,entry.historyId);
  assert.equal(tabs.next(["main.uc"],[]), null);
  view = open(reopened);
  assert.equal(view.state.selection.main.head,2);
  assert.equal(view.restored,"scroll");
  assert.ok(redo(view));
  assert.equal(reopened.text,"hello!");
});

test("reopen compares exact disk text and forgets mismatches even after a later revert", () => {
  const tabs = new ClosedTabs();
  const entry = new SourceDocument("a.uc","a\r\n");
  rememberSourceView(open(entry));
  tabs.remember(entry);
  const changed = tabs.restore(new SourceDocument(entry.path,"a\n"));
  assert.notEqual(changed.historyId,entry.historyId);
  assert.equal(open(changed).restored,undefined);
  assert.notEqual(tabs.restore(new SourceDocument(entry.path,entry.savedText)).historyId,entry.historyId);
  tabs.remember(entry);
  tabs.clear();
  assert.equal(tabs.next([entry.path],[]),null);
  assert.notEqual(tabs.restore(new SourceDocument(entry.path,entry.savedText)).historyId,entry.historyId);
});

test("discarded and conflicting tabs cannot bring back previous contents or identity", () => {
  for (const flags of [{dirty:true},{diskStatus:"changed"},{diskStatus:"unavailable"},{recovered:true}]) {
    const tabs = new ClosedTabs();
    const entry = Object.assign(new SourceDocument("a.uc","on disk"),flags);
    if (flags.dirty) entry.text = "discard me";
    tabs.remember(entry);
    assert.equal(tabs.next([entry.path],[]),null);
    const fresh = tabs.restore(new SourceDocument(entry.path,"on disk"));
    assert.notEqual(fresh.historyId,entry.historyId);
    assert.equal(fresh.text,"on disk");
  }
});

test("closed tabs are recent-first, bounded, and generated tabs retain only paths", () => {
  const tabs = new ClosedTabs();
  const first = new SourceDocument("0.uc","small");
  tabs.remember(first);
  for (let i=1;i<=10;i++) tabs.remember(new SourceDocument(i+".uc","a"));
  assert.equal(tabs.next([first.path],[]),null);
  const output = {key:"output:app.py",kind:"output",path:"app.py",get text(){throw Error("read preview")}};
  tabs.remember(output);
  assert.deepEqual(tabs.next(["10.uc"],[output]),{key:output.key,path:output.path,kind:"output"});
  assert.equal(tabs.next(["10.uc","9.uc"],[]).path,"10.uc");
  tabs.forget("source:10.uc");
  assert.equal(tabs.next(["10.uc","9.uc"],[]).path,"9.uc");
  const huge = new SourceDocument("long.uc","x".repeat(8*1024*1024+1));
  tabs.remember(huge);
  assert.equal(tabs.next([huge.path],[]).path,huge.path);
  assert.notEqual(tabs.restore(new SourceDocument(huge.path,huge.savedText)).historyId,huge.historyId);
});
