import assert from "node:assert/strict";
import test from "node:test";
import { EditorState } from "@codemirror/state";
import { SourceDocument, otherSources, recoveryContentHash } from "../src/source-document.js";

test("recovery hashes match Rust and the prior 64-bit implementation", () => {
  assert.equal(recoveryContentHash("hello"), "a430d84680aabd0b");
  for (const text of ["", "\0", "🌿\r\nα", "a".repeat(65537), "ß界🦊".repeat(8192)]) {
    let hash = 0xcbf29ce484222325n;
    for (const byte of new TextEncoder().encode(text)) {
      hash = BigInt.asUintN(64, (hash ^ BigInt(byte)) * 0x100000001b3n);
    }
    assert.equal(recoveryContentHash(text), hash.toString(16).padStart(16, "0"));
  }
});

test("a burst flattens only its last snapshot, once for all readers", () => {
  const entry = new SourceDocument("main.uc", "saved");
  let reads = 0;
  for (let i = 0; i < 50; i++) {
    entry.text = { toString() { reads++; return String(i); } };
  }
  assert.equal(reads, 0);
  assert.equal(entry.text, "49");
  assert.equal(entry.text, "49");
  assert.equal(reads, 1);
  assert.equal(entry.savedText, "saved");
});

test("new edits, recovery and empty replacements supersede cached text", () => {
  const entry = new SourceDocument("main.uc", "🌿");
  const state = EditorState.create({ doc: entry.text });
  entry.text = state.update({ changes: { from: 2, insert: "\nβ" } }).state.doc;
  const saving = entry.text;
  entry.text = state.doc;
  assert.equal(saving, "🌿\nβ");
  assert.equal(entry.text, "🌿");
  entry.text = "restored";
  assert.equal(entry.text, "restored");
  entry.text = "";
  assert.equal(entry.text, "");
});

test("overrides exclude the active buffer and outputs without reading either", () => {
  const active = new SourceDocument("main.uc", "");
  active.text = { toString() { throw new Error("active was flattened"); } };
  active.dirty = true;
  const changed = new SourceDocument("a.uc", "old");
  changed.text = EditorState.create({ doc: "new" }).doc;
  changed.dirty = true;
  const saved = new SourceDocument("b.uc", "saved");
  const output = { kind: "output", get text() { throw new Error("output was read"); } };
  const docs = [active, changed, saved, output];
  assert.deepEqual(otherSources(docs, active), { "a.uc": "new", "b.uc": "saved" });
  assert.deepEqual(otherSources(docs, active, true), { "a.uc": "new" });
});

function edit(entry, state, changes, review = false) {
  const next = state.update({changes}).state;
  entry.applyEditorChange(state.doc, next.doc, review);
  return next;
}

test("undo, redo and same-length replacements compare content including Unicode", () => {
  const source = new SourceDocument("main.uc", "🌿\r\nABC\r\n");
  let state = EditorState.create({doc:source.text});
  state = edit(source, state, {from:4, to:5, insert:"x"});
  assert.equal(source.dirty, true);
  assert.equal(source.text, "🌿\nAxC\n");
  state = edit(source, state, {from:4, to:5, insert:"B"});
  assert.equal(source.dirty, false);
  assert.equal(source.text, "🌿\r\nABC\r\n");
  state = edit(source, state, {from:0, to:state.doc.length, insert:""});
  assert.equal(source.dirty, true);
  state = edit(source, state, {from:0, insert:source.savedText});
  assert.equal(source.dirty, false);
  assert.equal(source.text, source.savedText);
});

test("a newer saved baseline supersedes a cached tree even during further edits", () => {
  const entry = new SourceDocument("main.uc", "old");
  let state = EditorState.create({doc:entry.text});
  state = edit(entry, state, {from:0, to:3, insert:"new"});
  const saving = entry.text;
  state = edit(entry, state, {from:3, insert:"!"});
  entry.savedText = saving;
  state = edit(entry, state, {from:0, to:4, insert:"old"});
  assert.equal(entry.dirty, true);
  state = edit(entry, state, {from:0, to:3, insert:"new"});
  assert.equal(entry.dirty, false);
  assert.equal(entry.text, "new");
});

test("reopened drafts use their own saved text and preserve other pending sources", () => {
  const active = new SourceDocument("main.uc", "main");
  const a = new SourceDocument("a.uc", "");
  const b = new SourceDocument("b.uc", "before");
  for (const doc of [a,b]) {
    doc.text = "draft";
    doc.dirty = true;
  }
  edit(a, EditorState.create({doc:a.text}), {from:0,to:5,insert:""});
  assert.equal(a.dirty, false);
  assert.deepEqual(otherSources([active,a,b], active, true), {"b.uc":"draft"});
  assert.equal(b.dirty, true);
});

test("explicit recovery or merge review stays pending until an ordinary edit", () => {
  const source = new SourceDocument("main.uc", "same");
  let state = EditorState.create({doc:source.text});
  state = edit(source, state, {from:0,to:4,insert:"same"}, true);
  assert.equal(source.dirty, true);
  source.savedText = "disk";
  state = edit(source, state, {from:0,to:4,insert:"disk"});
  assert.equal(source.dirty, false);
});

test("comparing equal-length edits never flattens the saved or current tree", () => {
  const source = new SourceDocument("main.uc", "a\n".repeat(50000));
  let state = EditorState.create({doc:source.text});
  const noFlatten = () => { throw Error("flattened during edit"); };
  for (let i=0; i<40; i++) {
    state.doc.toString = noFlatten;
    const after = state.update({changes:{from:80000, to:80001, insert:i%2 ? "a" : "b"}}).state;
    after.doc.toString = noFlatten;
    source.applyEditorChange(state.doc, after.doc);
    assert.equal(source.dirty, i%2 === 0);
    state = after;
  }
});
