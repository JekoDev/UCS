import assert from "node:assert/strict";
import { readdir, readFile } from "node:fs/promises";
import test from "node:test";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { EditorState } from "@codemirror/state";
import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import { classHighlighter, highlightTree } from "@lezer/highlight";

import { ucLanguage } from "../src/uc-language.js";

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
const parser = ucLanguage.parser;

function nodesFor(source, tree = parser.parse(source)) {
  const nodes = [];
  tree.iterate({
    enter(node) {
      nodes.push({
        name: node.name,
        from: node.from,
        to: node.to,
        text: source.slice(node.from, node.to),
        isError: node.type.isError,
      });
    },
  });
  return nodes;
}

test("models allow typed fields and field access without reserving local model identifiers", () => {
  const source = 'model Boxed { item: Item } model Item { id: Int; name: String } fn main() { let model: Boxed = Boxed(Item(1, "leaf")); print(model.item.name[0]); }';
  const nodes = nodesFor(source);
  assert.ok(!nodes.some(n => n.isError));
  assert.equal(nodes.filter(n => n.name === "ModelField").length, 3);
  assert.ok(nodes.some(n => n.name === "FieldSuffix" && n.text === ".item"));
  assert.ok(nodes.some(n => n.name === "FieldSuffix" && n.text === ".name"));
});

test("model arrays allow indexing and typed iteration", () => {
  const nodes = nodesFor('model Cart { items: Array<Item> } model Item { price: Float } fn main() { let c = Cart([Item(2.5)]); print(c.items[0].price); for item in c.items { print(item.price); } }');
  assert.ok(!nodes.some(n => n.isError));
  assert.ok(nodes.some(n => n.name === "ArrayElementType" && n.text === "Item"));
  assert.ok(nodes.some(n => n.name === "IndexSuffix" && n.text === "[0]"));
});

test("POST directives select a typed model body", () => {
  const nodes = nodesFor('model Data { id: Int } @post("/api/test") fn echo(body: Array<Data>) -> Array<Data> { return body; }');
  assert.ok(!nodes.some(node => node.isError));
  assert.ok(nodes.some(node => node.name === "AtApi" && node.text === "@post"));
});

test("API routes allow a target and export but reject a test or a second API directive", () => {
  const decl = 'fn greet(name: String) -> String { return name; }';
  const nodes = nodesFor('@target(python) @api("/api/greeting") export ' + decl);
  assert.ok(nodes.some(n => n.name === "ApiDirective"));
  assert.ok(!nodes.some(n => n.isError));
  for (const prefix of ['@test @api("/api/a") ', '@api("/api/a") @api("/api/b") ', '@api(42) ']) {
    assert.ok(errorsFor(parser.parse(prefix + decl)).length);
  }
});

function errorsFor(tree) {
  const errors = [];
  tree.iterate({
    enter(node) {
      if (node.type.isError) errors.push(node);
    },
  });
  return errors;
}

test("UC grammar parses the compiler fixture and every example without syntax errors", async () => {
  const exampleDir = resolve(repoRoot, "examples");
  const examples = (await readdir(exampleDir))
    .filter((name) => name.endsWith(".uc"))
    .sort();
  const fixture = resolve(repoRoot, "crates/uc-core/tests/fixtures/v0_1_all_productions.uc");
  const sources = [
    ["v0.1 compiler fixture", await readFile(fixture, "utf8")],
    ...await Promise.all(examples.map(async (name) => [
      `example ${name}`,
      await readFile(resolve(exampleDir, name), "utf8"),
    ])),
  ];

  for (const [label, source] of sources) {
    const errors = errorsFor(parser.parse(source));
    assert.deepEqual(errors.map(({ from, to }) => [from, to]), [], `${label} should match the compiler grammar`);
  }
});

test("UC grammar nodes receive CodeMirror syntax highlighting", () => {
  const source = [
    'import "math.uc";',
    "@test fn verified() { assert(true); }",
    "@target(python)",
    "export fn main() -> Unit {",
    "  let ratio: Float = 2.5E-3;",
    "  var values: Array<Int> = [1, 2];",
    "  let enabled: Bool = true;",
    '  let label: String = "ready"; // line comment',
    "  let disabled: Bool = false;",
    "  while (enabled) {",
    "    for item in values {",
    "      if (item > 1) { continue; } else { break; }",
    "    }",
    "  }",
    "  return;",
    "}",
    "/* block comment */",
  ].join("\n");
  const tree = parser.parse(source);
  assert.deepEqual(errorsFor(tree), []);

  const styles = [];
  highlightTree(tree, classHighlighter, (from, to, classes) => {
    styles.push({ from, to, text: source.slice(from, to), classes });
  });
  const classesFor = (text) => styles.find((style) => style.text === text)?.classes;

  for (const keyword of [
    "import", "export", "fn", "let", "var", "return", "if", "else",
    "while", "for", "in", "break", "continue",
  ]) {
    assert.match(classesFor(keyword) ?? "", /tok-keyword/, `${keyword} should be highlighted as a keyword`);
  }
  for (const typeName of ["Unit", "Float", "Array", "Int", "Bool", "String"]) {
    assert.match(classesFor(typeName) ?? "", /tok-typeName/, `${typeName} should be highlighted as a type`);
  }

  assert.match(classesFor("true") ?? "", /tok-bool/);
  assert.match(classesFor("@test") ?? "", /tok-meta/);
  assert.match(classesFor("@target") ?? "", /tok-meta/);
  assert.match(classesFor("2.5E-3") ?? "", /tok-number/);
  assert.match(classesFor('"ready"') ?? "", /tok-string/);
  assert.match(classesFor("->") ?? "", /tok-operator/);
  assert.match(classesFor("// line comment") ?? "", /tok-comment/);
  assert.match(classesFor("/* block comment */") ?? "", /tok-comment/);
});

test("malformed code recovers and keeps parsing following statements", () => {
  const source = "fn main() { let broken: Int = ; print(42); }";
  const tree = parser.parse(source);
  const nodes = nodesFor(source, tree);

  assert.ok(errorsFor(tree).length > 0, "malformed syntax should be marked in the tree");
  assert.ok(nodes.some((node) => node.name === "CallExpression" && node.text.startsWith("print")));
  assert.ok(nodes.some((node) => node.name === "Integer" && node.text === "42"));
});

test("UC grammar rejects unsupported operator chains and malformed argument lists", () => {
  const invalidSources = [
    "fn main() { let invalid: Bool = 1 < 2 < 3; }",
    "fn main() { var count: Int = 0; count += 1; }",
    "fn main() { print(1 2); }",
  ];

  for (const source of invalidSources) {
    assert.ok(errorsFor(parser.parse(source)).length > 0, `unsupported syntax should be marked: ${source}`);
  }
});

test("CodeMirror incrementally reparses syntax after an edit", () => {
  const original = "fn first() { print(1); }\nfn second() { print(2); }";
  const editedPosition = original.indexOf("1");
  const updated = `${original.slice(0, editedPosition)}9${original.slice(editedPosition + 1)}`;
  const state = EditorState.create({ doc: original, extensions: [ucLanguage] });
  const originalTree = ensureSyntaxTree(state, state.doc.length, 1000);
  const updatedTransaction = state.update({
    changes: { from: editedPosition, to: editedPosition + 1, insert: "9" },
  });
  const updatedState = updatedTransaction.state;
  const updatedTree = ensureSyntaxTree(updatedState, updatedState.doc.length, 1000);

  assert.ok(originalTree);
  assert.ok(updatedTree);
  assert.equal(state.doc.toString(), original, "the earlier editor state should remain unchanged");
  assert.equal(updatedState.doc.toString(), updated);
  assert.deepEqual(errorsFor(updatedTree), []);
  assert.ok(nodesFor(updated).some((node) => node.name === "Integer" && node.text === "9"));
});

test("CodeMirror editor state uses the UC parser", () => {
  const source = "fn main() { print(1); }";
  const state = EditorState.create({ doc: source, extensions: [ucLanguage] });
  const tree = ensureSyntaxTree(state, state.doc.length, 1000);

  assert.ok(tree);
  assert.deepEqual(errorsFor(tree), []);
  assert.equal(syntaxTree(state).type.name, "Source");
});
