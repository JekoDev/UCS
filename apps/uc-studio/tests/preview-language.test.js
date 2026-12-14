import assert from "node:assert/strict";
import test from "node:test";
import { EditorState } from "@codemirror/state";
import { syntaxTree, foldable, highlightingFor, language } from "@codemirror/language";
import { parsedState } from "./parsed-state.js";
import { classHighlighter, highlightTree, tags } from "@lezer/highlight";
import { editorAccess } from "../src/uc-language.js";
import { generatedIdentifier, highlightPreview, previewDestination, previewLanguage, previewTarget } from "../src/preview-language.js";

const symbol = "_uc_fn_10cdc8d4ac57cb30_main";
const local = "_uc_local_1234567890abcdef_input_value";
test("F12 prioritizes a declaration and Shift+F12 selects the caller's statement", async () => {
  const text = 'def f():\n    ' + symbol + '("Hello from UC xD")';
  const view = preview(text);
  await highlightPreview(view, "python", () => true);
  const path = "build/nested/helper.py";
  const position = text.indexOf(symbol) + 4;
  assert.deepEqual(previewDestination(view.state, path, position), {identifier:symbol});
  assert.deepEqual(previewDestination(view.state, path, position, true), {path, line:2});
  assert.deepEqual(previewDestination(view.state, path, text.indexOf("xD")), {path, line:2});
});
for (const [target, text] of [
  ["python", `def f(${local}):\n    for ${local} in [1]:\n        print(${local})`],
  ["javascript", `function f(${local}) { for (const ${local} of [1]) { console.log(${local}); } }`],
  ["rust", `fn f(${local}: i64) { for ${local} in [1] { consume(${local}); } }`],
]) {
  test(target + " recognizes generated parameters, loop bindings and reads", async () => {
    const view = preview(text);
    await highlightPreview(view, target, () => true);
    for (const match of text.matchAll(new RegExp(local, "g"))) {
      assert.equal(generatedIdentifier(view.state, match.index + 4), local);
    }
  });
}
test("resolve split JavaScript exports beyond the initial parser window", async () => {
  const text = "// generated runtime\n".repeat(220) + `module.exports = { ${symbol} };`;
  const view = preview(text);
  await highlightPreview(view, "javascript", () => true);
  assert.equal(generatedIdentifier(view.state, text.indexOf(symbol)), symbol);
});
for (const [target, text] of [
  ["python", `def ${symbol}():\n    ${symbol}()\n    print("${symbol}") # ${symbol}`],
  ["javascript", `function ${symbol}() { ${symbol}(); console.log("${symbol}"); } // ${symbol}`],
  ["rust", `pub fn ${symbol}() { module::${symbol}(); println!("${symbol}"); } // ${symbol}`],
]) {
  test(target + " identifies generated definitions and calls but skips text and comments", async () => {
    const view = preview(text);
    await highlightPreview(view, target, () => true);
    const positions = [...text.matchAll(new RegExp(symbol, "g"))].map(m => m.index);
    for (const [i, pos] of positions.entries()) {
      for (const offset of [0, 5, symbol.length]) {
        assert.equal(generatedIdentifier(view.state, pos + offset), i < 2 ? symbol : null);
      }
    }
  });
}

function preview(doc) {
  const view = {
    state: EditorState.create({ doc, extensions: [previewLanguage, editorAccess(false)] }),
    dispatch: spec => { view.state = view.state.update(spec).state; },
  };
  return view;
}

for (const [target, keyword, text] of [
  ["python", "def", 'def _uc_main():\n    print("hello")\n    return 42\n'],
  ["javascript", "function", 'function _uc_main() {\n  console.log("hello");\n  return 42n;\n}'],
  ["rust", "fn", 'fn _uc_main() -> i64 {\n    println!("hello");\n    42\n}'],
]) {
  test(target + " preview highlights and folds without rewriting source", async () => {
    const view = preview(text);
    await highlightPreview(view, target, () => true);
    const state = parsedState(view.state);
    assert.equal(state.facet(language).name, target);
    assert.equal(state.readOnly, true);
    assert.equal(state.doc.toString(), text);
    const tree = syntaxTree(state);
    const tokens = [];
    highlightTree(tree, classHighlighter, (from, to, classes) => {
      tokens.push([text.slice(from, to), classes]);
    });
    assert.ok(tokens.some(([token, classes]) => token === keyword && classes.includes("tok-keyword")));
    assert.ok(tokens.some(([token, classes]) => token.includes("hello") && classes.includes("tok-string")));
    assert.ok(highlightingFor(state, [tags.keyword]));
    assert.ok(foldable(state, 0, state.doc.line(1).to));
  });
}

test("compiler target takes priority over suffix and selected workspace target", () => {
  assert.equal(previewTarget({ path: "x.py", target: "rust" }, "javascript"), "rust");
  assert.equal(previewTarget({ path: "lib/tool.cjs" }, "python"), "javascript");
  assert.equal(previewTarget({ path: "main.RS" }, "python"), "rust");
  assert.equal(previewTarget({ path: "custom" }, "python"), "python");
});

test("a late language load cannot alter a closed tab and unknown targets stay plain", async () => {
  const view = preview("preview");
  let active = true;
  const loading = highlightPreview(view, "python", () => active);
  active = false;
  await loading;
  assert.equal(view.state.facet(language), null);
  await highlightPreview(view, "unknown", () => true);
  assert.equal(view.state.facet(language), null);
});
