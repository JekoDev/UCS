import assert from "node:assert/strict";
import { previewFiles, projectProblems, syncPreviewTabs } from "../src/live-preview.js";

// One accepted reply with the split visible and only a source tab open.
// Excludes compilation, IPC, editor rendering and the saved-plan comparison.
function measure(count) {
  const files = Array.from({length:count}, (_, i) => "src/pkg/module" + i + ".uc");
  const project = { files, diagnostics: [] };
  const documents = new Map([["source", { kind:"source" }]]);
  const absolute = path => "/work/" + path.split("/").join("/");
  const outputs = files.map(path => ({ path:path + ".py", contents:"print(1)", symbol:"fn:example" }));
  const live = new Map([[absolute(files[0]), [{message:"warning"}]]]);

  function previous(reply) {
    const paths = new Map();
    for (const file of files) {
      const path = absolute(file);
      paths.set(path, live.get(path) ?? []);
    }
    for (const [path, entries] of live) paths.set(path, entries);
    const covered = new Set(paths.keys());
    const saved = project.diagnostics.filter(item => !covered.has(item.path));
    const problems = [...saved, ...paths.values()].flat();
    const tabs = reply.map(item => ({...item, status:"live"}));
    const byPath = new Map(tabs.map(item => [item.path, item]));
    for (const doc of documents.values()) if (doc.kind === "output") doc.text = byPath.get(doc.path)?.contents;
    return [problems, reply.map(item => ({...item, status:"live"}))];
  }
  function current(reply) {
    const problems = projectProblems(project, live, absolute);
    syncPreviewTabs(documents, previewFiles([], reply), "source", null);
    return [problems, previewFiles([], reply)];
  }
  assert.deepEqual(current(outputs), previous(outputs));
  const results = { previous:[], current:[] };
  for (let i = 0; i < 35; i++) {
    for (const run of i % 2 ? [current, previous] : [previous, current]) {
      const reply = outputs.slice();
      const start = performance.now();
      const [problems, display] = run(reply);
      const elapsed = performance.now() - start;
      assert.equal(display.length, count);
      assert.equal(problems.length, 1);
      if (i >= 4) results[run.name].push(elapsed);
    }
  }
  const median = samples => samples.sort((a,b) => a-b)[15].toFixed(3);
  console.log(count, "sources and outputs, median ms", median(results.previous), "->", median(results.current));
}
for (const count of [100, 1000, 5000]) measure(count);
