import test from "node:test";
import assert from "node:assert/strict";
import { registry } from "../src/linter-plugins.js";

test("local linters persist without replacing an installed ID", () => {
  let value;
  const storage = { getItem: () => value, setItem: (_, text) => { value = text; } };
  const local = registry(storage);
  local.install({ id: "team" });
  assert.throws(() => local.install({ id:"team" }), /installed/);
  local.toggle("team");
  assert.equal(registry(storage).read()[0].enabled, false);
  local.toggle("team");
  assert.equal(local.read()[0].enabled, true);
  local.remove("team");
  assert.deepEqual(local.read(), []);
  for (let i = 0; i < 8; i++) local.install({ id: "team-" + i });
  assert.throws(() => local.install({ id:"extra" }), /limit/);
  assert.equal(local.read().length, 8);
});

test("corrupt local data is preserved", () => {
  const local = registry({ getItem: () => "[null]", setItem: () => assert.fail() });
  assert.throws(() => local.install({id:"test"}), /Invalid/);
});
