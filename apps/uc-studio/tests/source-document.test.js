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
