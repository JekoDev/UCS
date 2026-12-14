import test from "node:test";
import assert from "node:assert/strict";
import { EditorState } from "@codemirror/state";
import { parsedState } from "./parsed-state.js";
import { CompletionContext, nextSnippetField } from "@codemirror/autocomplete";
import { indentUnit, syntaxTree } from "@codemirror/language";
import { multipleCursors, ucLanguage } from "../src/uc-language.js";
import { sourceNavigation, sourceTrail, sourceSnippets } from "../src/source-navigation.js";

test("UC returns to the last open source across output tabs and skips closed or removed sources", () => {
  const nav = sourceNavigation();
  const source = path => ({path, key:"source:" + path, kind:"source"});
  const files = ["a.uc", "b.uc", "c.uc"];
  const b = source("b.uc"), c = source("c.uc");
  const docs = new Map([[b.key,b],[c.key,c]]);
  const output = {kind:"output",source:"a.uc"};
  nav.activate(c);
  nav.activate(output);
  nav.activate({kind:"output"});
  assert.equal(nav.destination(files, docs, output), "c.uc");
  assert.equal(nav.destination(files.slice(0,2), docs, output), "a.uc");
  docs.delete(c.key);
  assert.equal(nav.destination(files, docs, output), "a.uc");
  assert.equal(nav.destination(files, docs, {source:"gone.uc"}), "b.uc");
  nav.activate(b);
  nav.reset();
  assert.equal(nav.destination(files, docs, output), "a.uc");
  assert.equal(nav.destination(files, new Map()), "a.uc");
  assert.equal(nav.destination([], docs, output), undefined);
});

test("late source reads cannot take focus after a newer read, tab activation or workspace reset", () => {
  const nav = sourceNavigation();
  const first = nav.beginRead();
  assert.ok(first());
  const second = nav.beginRead();
  assert.ok(!first() && second());
  nav.activate({kind:"output"});
  assert.ok(!second());
  const third = nav.beginRead();
  nav.reset();
  assert.ok(!third());
});

function editor(source) {
  return parsedState(EditorState.create({
    doc: source.replace("|", ""),
    selection: { anchor: source.indexOf("|") },
    extensions: [ucLanguage, multipleCursors, indentUnit.of("    ")],
  }));
}
function options(state) {
  return sourceSnippets(new CompletionContext(state, state.selection.main.head, true));
}
function expand(source, label) {
  const state = editor(source);
  const result = options(state);
  const item = result.options.find(option => option.label === label);
  const view = { state, dispatch: tr => { view.state = tr.state; } };
  item.apply(view, item, result.from, state.selection.main.head);
  return view;
}

test("nested breadcrumbs point to the function name and control keywords", () => {
  const source = '@target(python) fn run() { for x in xs { if (true) { while (false) { | } } } }';
  assert.deepEqual(sourceTrail(editor(source)), ["run", "for", "if", "while"].map(name =>
    ({ label: name === "run" ? "run()" : name, pos: source.indexOf(name) })));
  assert.deepEqual(sourceTrail(editor("fn main() {}\n|")), []);
});

test("snippets follow block scope and skip comments and expressions", () => {
  assert.equal(options(editor("fn main() {}\nfn|")).options.length, 2);
  assert.equal(options(editor("fn main() {\n    if|\n}")).options.length, 7);
  for (const text of ["fn main() {\n    let x = pr|\n}", "/*\nfn|\n*/", "fn main() {\n print(\n pr|\n); }"]) {
    assert.equal(options(editor(text)), null, text);
  }
});

test("snippet fields link argument, return value and types", () => {
  const view = expand("fn|", "fn function");
  assert.equal(view.state.doc.toString(), "fn name(value: Int) -> Int {\n    return value;\n}");
  for (const word of ["value", "Int"]) {
    assert.ok(nextSnippetField(view));
    assert.deepEqual(view.state.selection.ranges.map(r => view.state.sliceDoc(r.from, r.to)), [word, word]);
  }
});

test("all snippet expansions parse and preserve block indentation", () => {
  for (const source of ["|", "fn main() {\n    |\n}"]) {
    for (const { label } of options(editor(source)).options) {
      const { state } = expand(source, label);
      assert.doesNotMatch(syntaxTree(parsedState(state)).toString(), /⚠/, label);
    }
  }
  assert.equal(expand("fn main() {\n    if|\n}", "if block").state.doc.toString(), "fn main() {\n    if (true) {\n        \n    }\n}");
});
