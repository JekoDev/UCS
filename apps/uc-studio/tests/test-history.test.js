import test from "node:test";
import assert from "node:assert/strict";
import { summarizeRun, readRuns, saveRun, clearRuns } from "../src/test-history.js";

function fixture() {
  const values = new Map();
  const storage = {getItem:key => values.get(key) ?? null, setItem:(k,v) => values.set(k,v), removeItem:k => values.delete(k)};
  const run = {names:["sum","other"], started:12, draft:true, target:"rust", cancelled:true,
    results:new Map([["sum", {label:"Passed", ms:5, detail:"secret"}]]), preview:"private"};
  return {values, storage, run};
}

test("history isolates workspaces, omits output and preserves incomplete results", () => {
  const {storage, run, values} = fixture();
  const summary = summarizeRun(run, 16);
  assert.equal(summary.ms, 4);
  assert.equal(summary.state, "Cancelled");
  assert.deepEqual(summary.cases, [{name:"sum",label:"Passed",ms:5},{name:"other",label:"Unfinished",ms:null}]);
  saveRun(storage,"a",run);
  saveRun(storage,"b",{...run, target:"python"});
  assert.doesNotMatch([...values.values()].join(""), /secret|private/);
  clearRuns(storage,"a");
  assert.deepEqual(readRuns(storage,"a"), []);
  assert.equal(readRuns(storage,"b")[0].target,"python");
});

test("history retains newest entries and bounds large batch summaries", () => {
  const {storage, run, values} = fixture();
  for(let i=0;i<35;i++) saveRun(storage,"workspace",{...run,started:i});
  assert.equal(readRuns(storage,"workspace").length,30);
  assert.equal(readRuns(storage,"workspace")[0].started,34);
  const names = Array.from({length:300},(_,i) => "x".repeat(200)+i);
  for(let i=0;i<10;i++) saveRun(storage,"workspace",{...run,names});
  const entries = readRuns(storage,"workspace");
  assert.ok(entries.length < 10);
  assert.equal(entries[0].cases.length,200);
  assert.equal(entries[0].unfinished,300);
  assert.ok([...values.values()][0].length <= 128*1024);
});

test("corrupt or unwritable storage does not replace existing entries", () => {
  const {storage,run,values} = fixture();
  saveRun(storage,"a",run);
  const key = [...values.keys()][0];
  const saved = values.get(key);
  assert.throws(() => saveRun({...storage,setItem(){ throw Error("quota"); }},"a",run));
  assert.equal(values.get(key),saved);
  for(const broken of ["{","[{}]","null","x".repeat(131073)]) {
    values.set(key,broken);
    assert.throws(() => saveRun(storage,"a",run));
    assert.equal(values.get(key),broken);
  }
  clearRuns(storage,"a");
  assert.deepEqual(readRuns(storage,"a"), []);
});
