import assert from "node:assert/strict";
import test from "node:test";
import { EditorState } from "@codemirror/state";
import { history, undo } from "@codemirror/commands";
import { mergePlan, mergedText, reviewMerge, applyMerge } from "../src/source-merge.js";

test("combine independent changes while keeping Unicode and the final newline", () => {
  const base = 'fn main() {\r\n    print("Hello from UC");\r\n}\r\n';
  const mine = base.replace("UC", "UC xD");
  const disk = "// 🌱\r\n" + base;
  assert.equal(mergedText(mergePlan(base, mine, disk)), "// 🌱\n" + mine.replaceAll("\r\n", "\n"));
  assert.equal(mergedText(mergePlan("a\nb\nc", "a\nc", "a\nb\nC")), "a\nC");
});

test("same-line edits require a decision and preserve both independent regions", () => {
  const parts = mergePlan("a\nb\nc\nd\ne", "A\nb\nmine\nd\ne", "a\nb\ndisk\nd\nE");
  assert.throws(() => mergedText(parts), /Unresolved/);
  const conflict = parts.find(p => p.line === 3);
  assert.equal(conflict.base, "c\n");
  conflict.choice = "mine";
  assert.equal(mergedText(parts), "A\nb\nmine\nd\nE");
  conflict.choice = "disk";
  assert.equal(mergedText(parts), "A\nb\ndisk\nd\nE");
});

test("coincident inserts, file deletion and overlapping replacements stay explicit", () => {
  for (const [base,mine,disk] of [["", "mine", "disk"], ["a\nb\n", "", "a\nB\n"],
    ["a\nb\nc\nd", "A\nc\nd", "a\nB\nd"], ["end", "first\nend", "second\nend"]]) {
    const parts = mergePlan(base,mine,disk);
    assert.throws(() => mergedText(parts));
    for (const part of parts) if (part.line) part.choice = "disk";
    assert.equal(mergedText(parts), disk);
  }
});

test("identical changes never duplicate lines and unchanged editor follows disk", () => {
  assert.equal(mergedText(mergePlan("x", "y\nx", "y\nx")), "y\nx");
  assert.equal(mergedText(mergePlan("x", "x", "")), "");
  assert.equal(mergedText(mergePlan("x", "", "x")), "");
});

test("cancel keeps the buffer, accepting an edited merge has one undo step", async () => {
  const elements = new Map();
  const dialog = {
    querySelector(id) {
      if (!elements.has(id)) elements.set(id, {});
      return elements.get(id);
    },
    showModal() {}, close() { this.onclose(); },
  };
  const review = () => reviewMerge(dialog, "main.uc", mergePlan("old", "mine", "disk"));
  const canceled = review();
  assert.ok(elements.get("#merge-apply").disabled);
  elements.get("#merge-cancel").onclick();
  assert.equal(await canceled, null);
  const accepted = review();
  elements.get("#merge-use-disk").onclick();
  assert.equal(elements.get("#merge-result").value, "disk");
  elements.get("#merge-result").value = "custom";
  elements.get("#merge-apply").onclick();
  const view = {state: EditorState.create({doc:"mine", extensions:[history(),EditorState.readOnly.of(true)]}),
    dispatch(spec) { view.state = spec.state ?? view.state.update(spec).state; }};
  applyMerge(view, await accepted);
  assert.equal(view.state.doc.toString(), "custom");
  const editable = {state: EditorState.create({doc:"mine",extensions:history()}),
    dispatch(spec) { editable.state = spec.state ?? editable.state.update(spec).state; }};
  applyMerge(editable, "custom");
  assert.ok(undo(editable));
  assert.equal(editable.state.doc.toString(), "mine");
});
