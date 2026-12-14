import test from "node:test";
import assert from "node:assert/strict";
import { EditorState } from "@codemirror/state";
import { ensureSyntaxTree } from "@codemirror/language";
import { destinationFile, preferredFile, previewChange, revealLine, sourceLocation, targetFiles } from "../src/side-preview.js";
import { recoveryContentHash } from "../src/source-document.js";
import { ucLanguage } from "../src/uc-language.js";

function cursor(source) {
  const state = EditorState.create({
    doc: source.replace("|", ""),
    selection: {anchor: source.indexOf("|")},
    extensions: [ucLanguage],
  });
  return sourceLocation(state, "src/lib.uc");
}

const outputs = [
  { path: "build/python/runtime.py", symbol: "entry-point" },
  { path: "build/python/helper.py", symbol: "fn:helper:123" },
  { path: "build/python/main.py", symbol: "fn:main:456" },
  { path: "build/python/manifest.json", target: "python", symbol: "generated-file-manifest" },
  { path: "build/javascript/main.js", target: "javascript" },
];

test("forward navigation requires matching output and reveals the indented statement", () => {
  const contents = 'def f():\n    print("Hello")';
  const file = {...outputs[1], contents};
  const hit = {path:file.path, line:2, hash:recoveryContentHash(contents)};
  assert.equal(destinationFile([file], "python", hit), file);
  assert.equal(destinationFile([file], "rust", hit), null);
  assert.equal(destinationFile([{...file, contents:"stale"}], "python", hit), null);
  assert.equal(destinationFile([file], "python", null), null);
  const view = {state:EditorState.create({doc:contents}), focus(){ this.focused = true; },
    dispatch(spec){ this.state = this.state.update(spec).state; }};
  assert.equal(revealLine(view, 3), false);
  assert.equal(revealLine(view, hit.line), true);
  assert.equal(view.state.selection.main.head, contents.indexOf("print"));
  assert.equal(view.focused, true);
});

test("live split filters by target and skips the generated inventory", () => {
  assert.deepEqual(targetFiles(outputs, "python"), outputs.slice(0, 3));
  assert.deepEqual(targetFiles(outputs, "javascript"), [outputs[4]]);
  assert.deepEqual(targetFiles(outputs, "rust"), []);
});

test("function split defaults to main and honors an explicit file while available", () => {
  const files = targetFiles(outputs, "python");
  assert.equal(preferredFile(files), outputs[2]);
  assert.equal(preferredFile(files, outputs[1].path), outputs[1]);
  assert.equal(preferredFile(files.slice(0, 2), outputs[2].path), outputs[1]);
  assert.equal(preferredFile([]), undefined);
});

const split = [
  {path: "main.py", symbol: "fn:main:11", source: "src/main.uc"},
  {path: "lib/a.py", symbol: "fn:alpha:22", source: "src/lib.uc"},
  {path: "custom/location.py", symbol: "fn:beta:33", source: "src/lib.uc"},
];

test("follow a cursor beyond the initial parse after background parsing catches up", () => {
  const doc = "// skipped text\n".repeat(3000) + "@target(python) fn last() { print(1); }";
  const state = EditorState.create({doc, selection:{anchor:doc.lastIndexOf("1")}, extensions:[ucLanguage]});
  assert.ok(ensureSyntaxTree(state, doc.length, 2000));
  assert.deepEqual(sourceLocation(state, "src/main.uc"), {path:"src/main.uc", name:"last", target:"python"});
});

test("follow the enclosing function across nested blocks and explicit output paths", () => {
  const location = cursor('fn alpha() {} @target(python) @file("custom/location.py") fn beta() { if (true) { print(1|); } }');
  assert.deepEqual(location, {path: "src/lib.uc", name: "beta", target: "python"});
  assert.equal(preferredFile(split, undefined, location), split[2]);
});

test("a pinned preview overrides cursor tracking until cleared or removed", () => {
  const location = cursor("fn alpha() { | }");
  assert.equal(preferredFile(split, split[2].path, location), split[2]);
  assert.equal(preferredFile(split.slice(0, 2), split[2].path, location), split[1]);
  assert.equal(preferredFile(split, undefined, location), split[1]);
});

test("file scope favors the current source, and foreign target declarations do not match", () => {
  assert.equal(preferredFile(split, undefined, cursor("|\nfn alpha() {}")), split[1]);
  const other = cursor("@target(javascript) fn beta() { | }");
  assert.equal(preferredFile(split, undefined, other), split[0]);
  assert.equal(preferredFile([], undefined, other), undefined);
});

test("the read-only pane follows the edited Python print below the runtime", () => {
  const before = "# runtime 🌱\n".repeat(90) + 'def main():\n    _uc_print("Hello from UC")\n';
  const after = before.replace("UC", "UC xD");
  const state = EditorState.create({doc: before, extensions: EditorState.readOnly.of(true)});
  const next = state.update(previewChange(state, before, after)).state;
  assert.equal(next.doc.toString(), after);
  assert.equal(next.selection.main.head, next.doc.line(92).from);
  assert.equal(next.readOnly, true);
});

test("replacing or removing the first line keeps the preview anchor in bounds", () => {
  for (const after of ["", "\nsecond", "edited"]) {
    const state = EditorState.create({doc: "old"});
    assert.equal(state.update(previewChange(state, "old", after)).state.selection.main.head, 0);
  }
});
