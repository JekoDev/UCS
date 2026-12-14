import assert from "node:assert/strict";
import test from "node:test";
import { EditorState } from "@codemirror/state";
import { parsedState } from "./parsed-state.js";
import { insideStringOrComment, ucLanguage } from "../src/uc-language.js";
import { inCall, signatureParts, plainDocs } from "../src/signature-help.js";

test("function documentation preserves plain text and ignores unexpected markup formats", () => {
  const value = "First 🌱\n<tag> & code";
  assert.equal(plainDocs({documentation:{kind:"plaintext", value}}), value);
  assert.equal(plainDocs({documentation:{kind:"markdown", value}}), undefined);
  assert.equal(plainDocs(null), undefined);
});

function at(source) {
  return inCall(parsedState(EditorState.create({
    doc: source.replace("|", ""),
    selection: { anchor: source.indexOf("|") },
    extensions: [ucLanguage],
  })));
}

test("offer hints within incomplete, nested and complete calls", () => {
  for (const call of ["print(|", "sum(1, |", "print(length(x)|)", "sum(1, |2)"]) {
    assert.equal(at("fn main() { " + call), true, call);
  }
});

test("typing in text skips automatic requests until the closing delimiter", () => {
  for (const sample of ['print("Hello from UC xD|")', 'print("🌱|")', 'print(/* hello| */ 1)', 'print(// hello|\n1)']) {
    const source = "fn main() { " + sample + "; }";
    const state = EditorState.create({doc: source.replace("|", ""), extensions: [ucLanguage]});
    assert.equal(insideStringOrComment(parsedState(state), source.indexOf("|")), true, sample);
    assert.equal(at(source), false, sample);
  }
  for (const sample of ['print("Hello"|)', 'print(abc|)', 'sum("hello", |1)']) {
    assert.equal(at("fn main() { " + sample + "; }"), true, sample);
  }
});

test("skip declarations, closed calls, and comments", () => {
  for (const source of ["fn main(|)", "fn main() { print(x)|", "fn main() { print(/* x| */)", "fn main() { print(// x|"]) {
    assert.equal(at(source), false, source);
  }
});

test("highlight by position when an earlier name ends with the active name", () => {
  const label = "fn sum(data: Int, a: Int) -> Int";
  const signatures = [{ label, parameters: [{ label: "data: Int" }, { label: "a: Int" }] }];
  assert.deepEqual(signatureParts({ signatures, activeParameter: 1 }), ["fn sum(data: Int, ", "a: Int", ") -> Int"]);
  assert.deepEqual(signatureParts({ signatures }), [label, "", ""]);
  assert.equal(signatureParts(null), null);
});
