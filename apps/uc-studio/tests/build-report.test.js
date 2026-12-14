import test from "node:test";
import assert from "node:assert/strict";
import { describeBuild } from "../src/build-report.js";

function describe(...changes) {
  const rows = changes.map((change, i) => ({ change, path: "build/" + i + ".py" }));
  return describeBuild({ success: true, stdout: JSON.stringify({ changes: rows }) });
}

test("generation distinguishes unchanged code from sidecar updates", () => {
  assert.equal(describe("unchanged").summary, "All outputs are up to date.");
  assert.equal(describe("manifestOnly").summary, "1 manifest only");
  const result = describe("unchanged", "updated", "created", "manifestOnly", "removed");
  assert.equal(result.summary, "1 created · 1 updated · 1 removed · 1 manifest only · 1 unchanged");
  assert.deepEqual(result.log.split("\n").slice(1), ["updated  build/1.py", "created  build/2.py", "removed  build/4.py"]);
});

test("large builds keep exact counts and bound console paths", () => {
  const result = describe(...Array(100).fill("created"));
  assert.equal(result.summary, "100 created");
  assert.equal(result.log.split("\n").length, 22);
  assert.match(result.log, /80 more$/);
});

test("generation preserves diagnostics and avoids claiming changes for unknown reports", () => {
  const error = describeBuild({ success: false, exit_code: 1, stderr: "bad source" });
  assert.equal(error.log, "bad source");
  assert.match(error.summary, /stopped/);
  assert.equal(describe("unknown").summary, "Generation completed.");
  assert.equal(describeBuild({ success: true, stdout: "[]", stderr: "warning" }).log, "[]\nwarning");
});
