import test from "node:test";
import assert from "node:assert/strict";
import { EditorState } from "@codemirror/state";
import { history, undo, undoDepth } from "@codemirror/commands";
import { captureEdit, replacementText, reviewEdit } from "../src/chat-edit.js";

const source = 'fn main() { print("Hello from UC"); }';
const answer = JSON.stringify({ replacement:"Goodbye" });
const candidate = source.replace("Hello", "Goodbye");

function fixture() {
  const anchor = source.indexOf("Hello");
  const view = { state:EditorState.create({doc:source, selection:{anchor,head:anchor+5}, extensions:[history()]}) };
  view.dispatch = change => { view.state = change.state ?? view.state.update(change).state; };
  const entry = {kind:"source",path:"main.uc",savedText:source};
  const context = {root:"project",entry,view,auto:false,overrides:() => ({"other.uc":"// dirty"})};
  const snapshot = captureEdit(context);
  const calls = [];
  const options = {
    current:() => context, active:() => true,
    validate:async args => { calls.push(args); return {diagnostics:[]}; },
    compare:async () => true,
  };
  return {context,view,calls,options,run:() => reviewEdit(snapshot,answer,options)};
}

test("edit accepts only a bounded replacement string", () => {
  for (const value of ["no", "null", "[]", "{}", '{"replacement":1}', "~~~"+answer,
    JSON.stringify({replacement:"x",path:"other.uc"}), ...[" ","\0","\u202e","é".repeat(32769)].map(replacement => JSON.stringify({replacement}))])
    assert.throws(() => replacementText(value));
  assert.equal(replacementText(JSON.stringify({replacement:"a\r\n\tb"})), "a\n\tb");
});

test("capture requires a UC source selection", () => {
  const {view,context} = fixture();
  assert.throws(() => captureEdit({...context,entry:{kind:"output"}}));
  view.dispatch({selection:{anchor:0}});
  assert.throws(() => captureEdit(context));
});

test("cancel leaves source and history untouched, apply revalidates and undoes once", async () => {
  const {view,options,calls,run,context} = fixture();
  options.compare = async ({before,after,label}) => {
    assert.equal(before,view.state.doc);
    assert.equal(after.toString(),candidate);
    assert.equal(label,context.auto ? "Apply and auto-generate" : "Apply to editor");
    return context.auto;
  };
  assert.equal(await run(),false);
  assert.equal(undoDepth(view.state),0);
  context.auto = true;
  assert.equal(await run(),true);
  assert.equal(calls.length,3);
  for (const args of calls) assert.deepEqual(args,{relativePath:"main.uc",contents:candidate,
    reviewedSource:source,overrides:{"other.uc":"// dirty"}});
  assert.equal(view.state.doc.toString(),candidate);
  assert.ok(undo(view));
  assert.equal(view.state.doc.toString(),source);
});

test("either validation can veto a change", async () => {
  for (const failAt of [1,2]) {
    const {view,options,run} = fixture();
    let count = 0;
    options.validate = async () => ({diagnostics:++count === failAt ? [{severity:"error",message:"bad UC"}] : []});
    await assert.rejects(run(),/bad UC/);
    assert.equal(undoDepth(view.state),0);
  }
});

test("stale workspace, pending operations and changed buffers prevent application", async () => {
  for (const mutate of [c => c.root = "other", c => c.auto = true, c => c.blocked = true,
    c => c.entry.savedText = "", c => c.entry = {...c.entry},
    c => c.view.dispatch({changes:{from:0,insert:"//"}})]) {
    const {context,options,run,view} = fixture();
    options.compare = async () => { mutate(context); return true; };
    await assert.rejects(run(),/changed/);
    assert.ok(!view.state.doc.toString().includes("Goodbye"));
  }
  const {context,options,run} = fixture();
  options.validate = async () => { context.overrides = () => ({}); return {diagnostics:[]}; };
  await assert.rejects(run(),/changed/);
});
