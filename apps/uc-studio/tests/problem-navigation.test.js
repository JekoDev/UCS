import test from "node:test";
import assert from "node:assert/strict";
import { adjacentProblem, offsetForColumn } from "../src/problem-navigation.js";

test("problem navigation follows project order, target and column in both directions", () => {
  const first = {path:"z.uc", line:2, column:3, target:"python"};
  const second = {...first, target:"rust"};
  const third = {...first, column:4};
  const last = {path:"a.uc", diagnostic:{span:{start:{line:1, column:1}}}};
  const step = (cursor, back = false) => adjacentProblem(
    [last, {path:"other.uc", line:4}, third, second, first, {...first}, {path:"z.uc", line:0}],
    ["z.uc","a.uc"], ["python","rust"], d => d.path, cursor, back);
  assert.equal(step(), first);
  assert.equal(step(null, true), last);
  assert.equal(step(first), second);
  assert.equal(step(second), third);
  assert.equal(step(third), last);
  assert.equal(step(first, true), last);
  assert.equal(step({...first, path:"a.uc"}), first);
  assert.equal(step(third, true), second);
  assert.equal(adjacentProblem([], [], [], d => d.path, null, false), undefined);
});

test("diagnostic columns count Unicode scalars and stop at end of line", () => {
  const line = {from:12, text:"a🐾e\u0301"};
  assert.equal(offsetForColumn(line, 1), 12);
  assert.equal(offsetForColumn(line, 3), 15);
  assert.equal(offsetForColumn(line, 4), 16);
  assert.equal(offsetForColumn(line, 99), 17);
});
