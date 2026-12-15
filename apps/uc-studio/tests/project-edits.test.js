import {ClosedTabs} from "../src/tab-history.js";
import assert from "node:assert/strict";
import test from "node:test";
import {EditorState} from "@codemirror/state";
import {history, isolateHistory, undo, redo, undoDepth} from "@codemirror/commands";
import {SourceDocument} from "../src/source-document.js";
import {relatedConflict, relatedEdits, relatedHistory, applyRelated, renamePlan} from "../src/project-edits.js";

const hit = (line, character) => ({
  range:{start:{line,character}, end:{line,character:character+3}}, newText:"longName",
});

test("rename ranges retain caller CRLF and use UTF-16 offsets after emoji", () => {
  const raw = "// ok\r\n😀 foo(foo())\r\nfoo()\r\n";
  const edits = [hit(2,0), hit(1,7), hit(1,3)];
  const next = "// ok\r\n😀 longName(longName())\r\nlongName()\r\n";
  assert.equal(renamePlan(raw, edits, "foo", "longName").after, next);
  const state = EditorState.create({doc:raw});
  const plan = renamePlan(state.doc.toString(), edits, "foo", "longName");
  assert.equal(state.update({changes:plan.changes}).state.doc.toString(), next.replaceAll("\r\n","\n"));
});

test("rename rejects stale, overlapping and out-of-line replacements", () => {
  for (const edits of [[], [null], [hit(0,0),hit(0,0)], [hit(0,5)], [hit(2,0)],
      [hit(0,-1)], [hit(0,1)], [{...hit(0,0),newText:"other"}]]) {
    assert.throws(() => renamePlan("foo\r\nfoo", edits, "foo", "longName"), /no longer matches/);
  }
});

test("coordinated history stays intact on conflict and restores previously dirty callers", () => {
  const active = new SourceDocument("decl.uc","fn foo() {}");
  const a = new SourceDocument("first.uc","foo()");
  const b = new SourceDocument("last.uc","foo()");
  b.text = "foo() // unsaved";
  b.dirty = true;
  const docs = new Map([active,a,b].map(entry => [entry.key,entry]));
  let state = EditorState.create({doc:active.text,extensions:[history(),relatedHistory]});
  let conflict;
  const dispatch = tr => {
    conflict = relatedConflict(docs,active,[tr]);
    if (conflict) return;
    for (const effect of tr.effects) if (effect.is(relatedEdits)) assert.ok(applyRelated(docs,effect.value));
    active.applyEditorChange(state.doc,tr.state.doc);
    state = tr.state;
  };
  dispatch(state.update({changes:{from:state.doc.length,insert:" // note"},userEvent:"input.type"}));
  const edits = [a,b].map(entry => ({entry,before:entry.text,after:entry.text.replace("foo","longName")}));
  dispatch(state.update({changes:{from:3,to:6,insert:"longName"},
    effects:relatedEdits.of(edits),annotations:isolateHistory.of("full")}));
  assert.equal(undoDepth(state),2);
  const renamed = [active,a,b].map(doc => doc.text);
  assert.deepEqual(renamed, ["fn longName() {} // note","longName()","longName() // unsaved"]);
  for (const change of ["edited","closed","reopened","disk","activeDisk"]) {
    if (change === "edited") b.text = "separate";
    if (change === "closed") docs.delete(b.key);
    if (change === "reopened") docs.set(b.key,new SourceDocument(b.path,renamed[2]));
    if (change === "disk") b.diskStatus = "changed";
    if (change === "activeDisk") active.diskStatus = "unavailable";
    const previous = state;
    undo({state,dispatch});
    assert.equal(conflict, change === "activeDisk" ? active.path : b.path);
    assert.equal(state,previous);
    assert.equal(a.text,renamed[1]);
    assert.equal(b.text, change === "edited" ? "separate" : renamed[2]);
    docs.set(b.key,b);
    b.text = renamed[2];
    active.diskStatus = b.diskStatus = "";
  }
  assert.ok(undo({state,dispatch}));
  assert.equal(conflict,null);
  assert.equal(active.text,"fn foo() {} // note");
  assert.equal(a.text,a.savedText);
  assert.equal(a.dirty,false);
  assert.equal(b.text,"foo() // unsaved");
  assert.equal(b.dirty,true);
  b.text = "new edit";
  redo({state,dispatch});
  assert.equal(conflict,b.path);
  assert.equal(a.text,a.savedText);
  b.text = "foo() // unsaved";
  assert.ok(redo({state,dispatch}));
  assert.deepEqual([active,a,b].map(doc => doc.text),renamed);
});

test("reopening an unchanged caller reconnects the original history to the fresh buffer", () => {
  const tabs = new ClosedTabs();
  const active = new SourceDocument("decl.uc","fn foo() {}");
  const caller = new SourceDocument("caller.uc","foo()");
  const docs = new Map([[active.key,active],[caller.key,caller]]);
  const edit = {entry:caller,before:"foo()",after:"bar()"};
  const transaction = {effects:[relatedEdits.of([edit])]};
  tabs.remember(caller);
  docs.delete(caller.key);
  assert.equal(relatedConflict(docs,active,[transaction]),caller.path);
  const reopened = tabs.restore(new SourceDocument(caller.path,"foo()"));
  docs.set(caller.key,reopened);
  assert.equal(relatedConflict(docs,active,[transaction]),null);
  assert.ok(applyRelated(docs,[edit]));
  assert.equal(reopened.text,"bar()");
  assert.equal(reopened.dirty,true);
  assert.equal(caller.text,"foo()");
  assert.equal(docs.get(caller.key),reopened);
  reopened.diskStatus = "changed";
  const inverse = {entry:caller,before:"bar()",after:"foo()"};
  assert.equal(applyRelated(docs,[inverse]),false);
  assert.equal(reopened.text,"bar()");
  reopened.diskStatus = "";
  assert.ok(applyRelated(docs,[inverse]));
  assert.equal(reopened.dirty,false);
  tabs.remember(reopened);
  const changed = tabs.restore(new SourceDocument(caller.path,"foo() // new"));
  docs.set(caller.key,changed);
  changed.text = "foo()";
  assert.equal(relatedConflict(docs,active,[transaction]),caller.path);
  assert.equal(applyRelated(docs,[edit]),false);
});
