import test from "node:test";
import assert from "node:assert/strict";
import { EditorState } from "@codemirror/state";
import { projectProblems, splitFrame } from "../src/live-preview.js";
import { currentPreview, previewBase, livePlanChanges, previewEdit, previewFiles, previewResult, syncPreviewTabs, validationInput, previewTimer, splitDelay, previewWarning, validationQueue } from "../src/live-preview.js";

test("preview reuse follows the accepted revision and preserves fresh metadata", () => {
  const first = previewResult(null, {diagnostics: [], preview_revision: "1",
    outputs: [{path:"old.py", contents:"🐾"}, {path:"main.py", contents:"old"}]});
  const delta = () => ({diagnostics: [], preview_revision:"2", preview_base:"1",
    outputs:[{path:"new.py", contents:null, source:"lib.uc"}, {path:"main.py", contents:"new"}]});
  const paused = previewResult(first.files, {diagnostics:[{severity:"error"}], outputs:[]});
  assert.equal(previewBase(paused.files), "1");
  const next = previewResult(paused.files, delta());
  assert.equal(previewBase(next.files), "2");
  assert.equal(next.pathsChanged, true);
  assert.deepEqual(next.files, [{path:"new.py", contents:"🐾", source:"lib.uc"}, {path:"main.py", contents:"new"}]);
  assert.throws(() => previewResult(null, delta()), /revision mismatch/);
  assert.throws(() => previewResult(next.files, delta()), /revision mismatch/);
  assert.throws(() => previewResult(null, {...delta(), preview_base:null}), /Missing preview/);
});

const saved = [{ path: "main.py", contents: 'def main():\n    _uc_print("Hello from UC")', status: "conflict" }];
const live = [{ path: "main.py", contents: saved[0].contents.replace("UC", "UC xD") }];

test("slow split frames cannot advance the accepted revision or change output ownership", () => {
  const previous = previewResult(null, {diagnostics: [], outputs: saved, preview_revision:"accepted"}).files;
  const response = {diagnostics: [], outputs:live, preview_base:"accepted", preview_revision:"older-edit"};
  assert.deepEqual(splitFrame(previous, saved, response), [{...live[0], status:"live"}]);
  assert.equal(previewBase(previous), "accepted");
  assert.equal(previous[0].status, "conflict");
  assert.equal(splitFrame(previous, saved, {...response, diagnostics:[{severity:"error"}]}), null);
  for (const outputs of [[], [...live, ...live], [{...live[0], path:"other.py"}], [{...live[0], target:"rust"}]]) {
    assert.equal(splitFrame(previous, saved, {...response, outputs}), null);
  }
});

test("manual generation waits for the busy validator and supersedes queued edits", async () => {
  const calls = [];
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  const enqueue = validationQueue(async job => {
    calls.push(job);
    if (job === "active") await gate;
    return job;
  });
  const active = enqueue("active");
  const replaced = enqueue("typing");
  const manual = enqueue("generate");
  assert.equal(await replaced, undefined);
  assert.deepEqual(calls, ["active"]);
  release();
  assert.equal(await active, "active");
  assert.equal(await manual, "generate");
  assert.deepEqual(calls, ["active", "generate"]);
});

test("a superseded generation check returns no approval and an exception releases the queue", async () => {
  const enqueue = validationQueue(async job => {
    if (job === "failed") throw new Error("validation failed");
    return true;
  });
  const failed = enqueue("failed");
  const manual = enqueue("generate");
  const next = enqueue("latest");
  await assert.rejects(failed, /validation failed/);
  assert.equal(await manual, undefined);
  assert.equal(await next, true);
});

test("split refresh adapts to heavy validation and returns to a short typing delay", () => {
  let delay = splitDelay(0, 0);
  assert.equal(delay, 90);
  assert.equal(splitDelay(delay, 65.2), 131);
  delay = splitDelay(delay, 1300);
  assert.equal(delay, 400);
  delay = splitDelay(delay, 8);
  assert.equal(delay, 300);
  for (let i = 0; i < 6; i++) delay = splitDelay(delay, 10);
  assert.equal(delay, 90);
});

test("opening Python immediately after typing flushes just the latest UC edit once", () => {
  const calls = [];
  const timers = new Set();
  const timer = previewTimer(job => calls.push(job), {
    performance: { now: () => 0 },
    setTimeout(fn) { timers.add(fn); return fn; },
    clearTimeout(fn) { timers.delete(fn); },
  });
  timer.schedule("Hello from UC x", 400);
  timer.schedule("Hello from UC xD", 400);
  assert.equal(timers.size, 1);
  assert.deepEqual(calls, []);
  timer.flush();
  timer.flush();
  assert.equal(timers.size, 0);
  assert.deepEqual(calls, ["Hello from UC xD"]);
  timer.schedule("discard", 400);
  timer.cancel();
  timer.flush();
  assert.equal(calls.length, 1);
});

test("continuous split typing keeps a deadline and flushes only the latest source", () => {
  let now = 0;
  const calls = [];
  const timers = new Map();
  const timer = previewTimer(job => calls.push(job), {
    performance: { now: () => now },
    setTimeout(fn, delay) { timers.set(fn, now + delay); return fn; },
    clearTimeout(fn) { timers.delete(fn); },
  });
  for (; now < 420; now += 45) timer.schedule(now, 90, 420);
  assert.deepEqual([...timers.values()], [420]);
  now = 420;
  timers.keys().next().value();
  assert.deepEqual(calls, [405]);
  assert.equal(timers.size, 0);
  timer.schedule("next", 90, 420);
  assert.deepEqual([...timers.values()], [510]);
  now = 470;
  timer.schedule("closed", 400);
  assert.deepEqual([...timers.values()], [870]);
  timer.cancel();
  now = 865;
  timer.schedule("new project", 90, 420);
  assert.deepEqual([...timers.values()], [955]);
});

test("live plan tracks the xD edit, an undo and the generated snapshot without changing conflicts", () => {
  assert.deepEqual(livePlanChanges(saved, live), [{path: "main.py", status: "changed"}]);
  assert.deepEqual(livePlanChanges(saved, saved), []);
  assert.deepEqual(livePlanChanges(live, null), []);
  assert.deepEqual(livePlanChanges(live, live), []);
  assert.equal(saved[0].status, "conflict");
});

test("split path changes distinguish absent outputs from files marked for deletion", () => {
  const manifest = {path: "files.json", symbol: "generated-file-manifest"};
  const renamed = [{path: "renamed.py", contents: live[0].contents}];
  assert.deepEqual(livePlanChanges([...saved, manifest], renamed), [
    {path: "renamed.py", status: "added"}, {path: "main.py", status: "absent"},
  ]);
  assert.deepEqual(livePlanChanges([], [manifest]), []);
  assert.deepEqual(livePlanChanges(saved, []), [{path: "main.py", status: "absent"}]);
});

test("an older result cannot replace the newest plan when switching between dirty sources", () => {
  const {source, documents} = setup();
  source.path = "main.uc";
  const helper = {key: "source:extra.uc", kind: "source", path: "extra.uc", dirty: true, text: "first"};
  documents.set(helper.key, helper);
  const first = validationInput(documents, source);
  helper.text = "second";
  const second = validationInput(documents, helper);
  const current = [second, first].filter(input => input.isCurrent());
  assert.deepEqual(current, [second]);
  const paused = previewResult(live, {diagnostics: [{severity: "error"}], outputs: []});
  assert.deepEqual(livePlanChanges(saved, paused.files), [{path: "main.py", status: "changed"}]);
});

function setup() {
  const entry = { key: "output:main.py", path: "main.py", kind: "output", text: saved[0].contents };
  const source = { key: "source:main.uc", kind: "source", dirty: true, text: "unsaved" };
  const documents = new Map([[entry.key, entry], [source.key, source]]);
  const view = {
    state: EditorState.create({ doc: entry.text, extensions: EditorState.readOnly.of(true), selection: { anchor: 18 } }),
    dispatch(spec) { this.state = this.state.update(spec).state; },
  };
  return { entry, source, documents, view };
}

test("live Python preview replaces the visible read-only buffer without changing the saved plan", () => {
  const { entry, documents, view } = setup();
  syncPreviewTabs(documents, previewFiles(saved, live), entry.key, view);
  assert.match(view.state.doc.toString(), /Hello from UC xD/);
  assert.equal(view.state.selection.main.head, 18);
  assert.equal(view.state.readOnly, true);
  assert.equal(entry.text, live[0].contents);
  assert.equal(saved[0].status, "conflict");
  assert.doesNotMatch(saved[0].contents, /xD/);
});

test("generation updates background tabs without replacing the active UC editor", () => {
  const { entry, source, documents } = setup();
  const generated = [{ path: entry.path, contents: "generated after save" }];
  syncPreviewTabs(documents, previewFiles(generated, null), source.key, { dispatch: assert.fail });
  assert.equal(entry.text, "generated after save");
  assert.equal(source.text, "unsaved");
  assert.equal(source.dirty, true);
});

test("discard restores saved text and removed split outputs cannot show stale content", () => {
  const { entry, documents, view } = setup();
  for (const outputs of [live, saved, [], saved]) {
    syncPreviewTabs(documents, outputs, entry.key, view);
    assert.equal(view.state.doc.toString(), outputs[0]?.contents ?? "");
    assert.equal(entry.unavailable, !outputs.length);
  }
});

test("identical output leaves the current selection and scroll state alone", () => {
  const { entry, documents } = setup();
  syncPreviewTabs(documents, saved, entry.key, { dispatch: assert.fail });
});

test("manual preview includes all dirty sources without saving any of them", () => {
  const { source, documents } = setup();
  const helper = { key: "source:helper.uc", path: "helper.uc", kind: "source", dirty: true, text: "new helper" };
  source.path = "main.uc";
  documents.set(helper.key, helper);
  const input = validationInput(documents, source);
  assert.deepEqual(input.args, {relativePath: "main.uc", contents: "unsaved", overrides: {"helper.uc": "new helper"}, preview: true});
  assert.ok(input.isCurrent());
  assert.ok(source.dirty && helper.dirty);
  helper.text = "changed again";
  assert.equal(input.isCurrent(), false);
  assert.equal(input.args.overrides["helper.uc"], "new helper");
});

test("saving, closing, replacing or adding dirty sources invalidates an outstanding result", () => {
  const { source, documents } = setup();
  const first = validationInput(documents, source);
  source.dirty = false;
  assert.equal(first.isCurrent(), false);
  const clean = validationInput(documents, source);
  assert.equal(clean.args.preview, false);
  documents.set("source:extra.uc", {kind: "source", path: "extra.uc", dirty: true, text: "x"});
  assert.equal(clean.isCurrent(), false);
  const second = validationInput(documents, source);
  documents.delete("source:extra.uc");
  assert.equal(second.isCurrent(), false);
  documents.set(source.key, {...source});
  assert.equal(clean.isCurrent(), false);
});

test("the paused preview identifies the blocking error and distinguishes an empty pane", () => {
  const error = {severity:"error", line:2, column:11, target:"python", code:"UC2010", message:"Unknown name"};
  const result = previewResult(null, {diagnostics:[{severity:"warning"}, error], outputs:[]});
  assert.equal(result.error, error);
  assert.deepEqual(previewWarning(result.error, false, "src/main.uc"), {
    title:"No valid preview", detail:"src/main.uc:2:11 · python · UC2010 · Unknown name",
  });
  assert.equal(previewWarning(error, true, "src/main.uc").title, "Showing last valid code");
  assert.equal(previewWarning(null, true, ""), null);
});

test("compiler errors retain the last valid preview until the next successful edit", () => {
  const paused = previewResult(live, { diagnostics: [{severity: "error"}], outputs: [] });
  assert.equal(paused.files, live);
  assert.match(paused.label, /paused/);
  const resumed = previewResult(paused.files, {diagnostics: [{severity: "warning"}], outputs: saved});
  assert.equal(resumed.error, null);
  assert.equal(resumed.files, saved);
  assert.equal(resumed.label, "");
  assert.equal(resumed.pathsChanged, false);
  assert.equal(previewResult(saved, { diagnostics: [], outputs: [] }).pathsChanged, true);
});

test("preview edits retain unchanged runtime lines and avoid splitting UTF-16 pairs", () => {
  const before = "# runtime\n".repeat(2000) + saved[0].contents;
  const change = previewEdit(before, before.replace("UC", "UC xD"));
  assert.equal(change.insert, " xD");
  assert.equal(change.from, change.to);
  assert.ok(change.from > 19000);
  for (const [a, b] of [["🌳", "🌱"], ["😀", "🨀"], ["", "hi"], ["old\n", ""]]) {
    assert.deepEqual(previewEdit(a, b), {from: 0, to: a.length, insert: b});
  }
});

test("live problems preserve source order and suppress stale saved issues without empty groups", () => {
  const saved = [{path:"/a.uc"}, {path:"/b.uc"}, {path:"/outside"}, {path:"/project"}, {message:"global"}];
  const project = {files:["a.uc","b.uc"], diagnostics:saved};
  let visits = 0;
  const absolute = path => { visits++; return "/" + path; };
  assert.deepEqual(projectProblems(project, null, absolute), saved);
  assert.deepEqual(projectProblems(project, new Map(), absolute), saved.slice(2));
  const live = new Map([["/outside",["external"]], ["/b.uc",["b"]], ["/a.uc",["a1","a2"]], ["/other",["other"]]]);
  assert.deepEqual(projectProblems(project, live, absolute), [...saved.slice(3),"a1","a2","b","external","other"]);
  assert.equal(visits, 2);
  project.files = ["b.uc"];
  assert.deepEqual(projectProblems(project, live, absolute), [saved[3], saved[4], "b","external","a1","a2","other"]);
  assert.equal(visits, 3);
  assert.deepEqual(projectProblems(project, null, absolute), saved);
});

test("clean edits and single diagnostics do not scan the workspace", () => {
  const project = {files:["a.uc"], diagnostics:[]};
  assert.deepEqual(projectProblems(project, new Map(), assert.fail), []);
  const group = [{message:"error"}];
  assert.deepEqual(projectProblems(project, new Map([["a.uc",group]]), assert.fail), group);
  syncPreviewTabs(new Map([["a", {kind:"source"}]]), [{get path() { assert.fail(); }}], "a", null);
});

test("display projections are shared per reply and invalidated by new metadata", () => {
  const reply = [{path:"app.py", contents:"a", status:"conflict"}];
  const first = previewFiles([], reply);
  assert.equal(first, previewFiles([], reply));
  assert.equal(first[0].status, "live");
  assert.equal(reply[0].status, "conflict");
  const second = previewFiles([], [{...reply[0],source:"moved.uc"}]);
  assert.notEqual(first, second);
  assert.equal(second[0].source, "moved.uc");
  assert.equal(previewFiles(reply, null), reply);
});

test("source navigation preserves a graph only for its accepted unmodified input", () => {
  const {source, documents} = setup();
  source.path = "main.uc";
  const helper = {key:"source:other.uc", path:"other.uc", kind:"source", dirty:true, text:"draft"};
  documents.set(helper.key, helper);
  const input = validationInput(documents, source);
  const result = () => ({diagnostics:[], outputs:[{path:"main.py",contents:"preview"}]});
  const files = previewResult(null, result(), input).files;
  assert.equal(currentPreview(files, ""), true);
  assert.equal(currentPreview(files, "Updating preview…"), false);
  assert.equal(currentPreview(files, "Preview paused"), false);
  assert.equal(currentPreview(previewResult(files, result()).files, ""), false);
  assert.equal(currentPreview(null, ""), false);
  helper.text = "other draft";
  assert.equal(currentPreview(files, ""), false);
  helper.text = "draft";
  source.path = "renamed.uc";
  assert.equal(currentPreview(files, ""), false);
  source.path = "main.uc";
  source.text = "new source";
  assert.equal(currentPreview(files, ""), false);
});
