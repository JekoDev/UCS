import test from "node:test";
import assert from "node:assert/strict";
import { batchReport, visibleTests } from "../src/test-batch.js";

test("the confirmed batch uses exactly the visible names in order", () => {
  const cases = [{name:"Alpha", path:"one.uc"}, {name:"beta", path:"lib/two.uc"}];
  assert.deepEqual(visibleTests(cases, " ALP "), [cases[0]]);
  assert.deepEqual(visibleTests(cases, "LIB/"), [cases[1]]);
  assert.deepEqual(visibleTests(cases, "none"), []);
  assert.deepEqual(visibleTests(cases, ""), cases);
});

test("cancelled batches distinguish unfinished tests and retain prior failures", () => {
  const batch = batchReport(["a","b","c","d"]);
  batch.record({name:"a", report:{passed:false, status:"Timed out", elapsed_ms:10000}});
  batch.record({name:"b", error:"tool unavailable"});
  batch.record({name:"c", report:{passed:true, stdout:"ok", elapsed_ms:2}});
  assert.equal(batch.results.get("a").label, "Timed out");
  assert.equal(batch.results.get("b").detail, "tool unavailable");
  assert.equal(batch.summary(), "1 passed · 2 failed · 1 unfinished");
  assert.equal(batch.outcome, "failed");
  assert.throws(() => batch.record({name:"b", error:"duplicate"}));
});

test("batch output is bounded independently of the number of cases", () => {
  const batch = batchReport(["a","b"]);
  batch.record({name:"a", report:{passed:true, stdout:"x".repeat(512 * 1024)}});
  batch.record({name:"b", report:{passed:true, stdout:"excess"}});
  assert.match(batch.results.get("b").detail, /limit reached/);
  assert.equal(batch.summary(), "2 passed · 0 failed");
  assert.equal(batch.outcome, "passed");
});
