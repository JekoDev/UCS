import assert from "node:assert/strict";
import test from "node:test";
import { EditorState } from "@codemirror/state";
import { history, undo } from "@codemirror/commands";
import { SearchQuery, replaceNext, setSearchQuery } from "@codemirror/search";
import { editorSearch, openReplace, replaceDocumentMatches } from "../src/editor-search.js";
import { editorAccess } from "../src/uc-language.js";

function editor(doc, query, writable = true) {
  const view = {
    state: EditorState.create({ doc, extensions: [editorSearch, editorAccess(writable), history()] }),
    dispatch: transaction => { view.state = view.state.update(transaction).state; },
  };
  view.dispatch({ effects: setSearchQuery.of(new SearchQuery(query)) });
  return view;
}

test("replace all respects case and word boundaries and can be undone once", () => {
  const text = "rate Rate rate2\nrate";
  const view = editor(text, { search: "rate", replace: "amount", caseSensitive: true, wholeWord: true });
  assert.equal(replaceDocumentMatches(view), "Replaced 2 matches");
  assert.equal(view.state.doc.toString(), "amount Rate rate2\namount");
  assert.equal(undo({ state: view.state, dispatch: tr => { view.state = tr.state; } }), true);
  assert.equal(view.state.doc.toString(), text);
});

test("regex replacement uses capture groups across lines after Unicode", () => {
  const view = editor("🌿 item12\nitem45", { search: "item([0-9]+)", replace: "value_$1", regexp: true });
  assert.equal(replaceDocumentMatches(view), "Replaced 2 matches");
  assert.equal(view.state.doc.toString(), "🌿 value_12\nvalue_45");
});

test("single replacement changes only the selected match", () => {
  const view = editor("abc abc", { search: "abc", replace: "x" });
  view.dispatch({ selection: { anchor: 0, head: 3 } });
  assert.equal(replaceNext(view), true);
  assert.equal(view.state.doc.toString(), "x abc");
});

test("invalid expressions, empty results and large match sets leave text intact", () => {
  const view = editor("x", { search: "[", regexp: true });
  assert.equal(replaceDocumentMatches(view), false);
  assert.equal(view.state.doc.toString(), "x");
  assert.equal(replaceDocumentMatches(editor("x", { search: "y" })), "No matches");
  const many = editor("x".repeat(10001), { search: "x", replace: "y" });
  assert.match(replaceDocumentMatches(many), /10,000/);
  assert.equal(many.state.doc.toString(), "x".repeat(10001));
});

test("repeated capture expansion is bounded before any edits", () => {
  const original = "a".repeat(8192);
  const view = editor(original, { search: "(a+)", replace: "$1".repeat(1500), regexp: true });
  assert.match(replaceDocumentMatches(view), /too large/);
  assert.equal(view.state.doc.toString(), original);
});

test("read-only previews allow queries and block all replace paths", () => {
  const query = { search: "rate", replace: "cost" };
  const view = editor("RATE", query, false);
  const cursor = new SearchQuery(query).getCursor(view.state);
  assert.equal(cursor.next().value.to, 4);
  assert.equal(openReplace(view), false);
  assert.equal(replaceNext(view), false);
  assert.equal(replaceDocumentMatches(view), false);
  assert.equal(view.state.doc.toString(), "RATE");
});
