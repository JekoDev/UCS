import assert from "node:assert/strict";
import { cpus } from "node:os";
import { EditorState } from "@codemirror/state";
import { SourceDocument, recoveryContentHash } from "../src/source-document.js";

function priorHash(text) {
  let hash = 0xcbf29ce484222325n;
  for (const byte of new TextEncoder().encode(text)) {
    hash ^= BigInt(byte);
    hash = BigInt.asUintN(64, hash * 0x100000001b3n);
  }
  return hash.toString(16).padStart(16, "0");
}

// Measure state transactions and source snapshots only. No DOM or language server.
function burst(source, eager, count) {
  const entry = new SourceDocument("main.uc", source);
  let state = EditorState.create({ doc: source });
  const position = source.indexOf("// ") + 3;
  const samples = [];
  for (let i = 0; i < count; i++) {
    const start = performance.now();
    state = state.update({ changes: { from: position, insert: "x" } }).state;
    entry.text = eager ? state.doc.toString() : state.doc;
    samples.push(performance.now() - start);
  }
  const start = performance.now();
  const final = entry.text;
  const read = performance.now() - start;
  assert.equal(final, source.slice(0, position) + "x".repeat(count) + source.slice(position));
  samples.sort((a, b) => a - b);
  return { samples, read };
}

console.log(process.version, process.platform, process.arch, cpus()[0].model);
for (const kib of [64, 1024, 4096]) {
  const line = '    print("Hello from UC");\n';
  const source = "fn main() {\n    // edit\n" + line.repeat(Math.floor(kib * 1024 / line.length)) + "}\n";
  const expected = priorHash(source);
  for (const hash of [priorHash, recoveryContentHash]) {
    assert.equal(hash(source), expected);
    const times = Array.from({ length: 5 }, () => {
      const start = performance.now();
      const result = hash(source);
      const elapsed = performance.now() - start;
      assert.equal(result, expected);
      return elapsed;
    });
    console.log(kib, hash.name, "median ms", times.sort((a, b) => a - b)[2].toFixed(3));
  }
  for (const eager of [true, false]) burst(source, eager, 5);
  const results = [[], []];
  for (let i = 0; i < 4; i++) {
    for (const mode of [i % 2, 1 - i % 2]) results[mode].push(burst(source, mode === 0, 25));
  }
  results.forEach((runs, i) => {
    const edits = runs.flatMap(run => run.samples).sort((a, b) => a - b);
    const read = runs.reduce((n, run) => n + run.read, 0) / runs.length;
    console.log(kib, i ? "deferred" : "eager", "p50/p95/mean final read (ms)",
      ...[edits[49], edits[94], read].map(n => n.toFixed(3)));
  });
}
