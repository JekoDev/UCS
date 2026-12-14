import test from "node:test";
import assert from "node:assert/strict";
import { EditorState } from "@codemirror/state";
import { recoveryContentHash } from "../src/source-document.js";
import { toolRows, versionStatus, toolchainDialog, nativeStatus, nativeOffset, validationJobs } from "../src/toolchains.js";

const inventory = [
  {target: "python", paths: ["python3", "python"], minimum: [3,12,0]},
  {target: "javascript", paths: [], minimum: [24,0,0]},
  {target: "rust", paths: ["rustc"], minimum: [1,85,0]},
];

test("active and configured targets appear first, with setup help for missing tools", () => {
  const rows = toolRows(inventory, ["javascript","rust"], "rust");
  assert.deepEqual(rows.map(row => row.scope), ["Active target","Project target",""]);
  assert.equal(rows[1].name, "Node.js");
  assert.match(rows[1].guide, /nodejs.org/);
  assert.equal(rows[1].minimum, "24.0.0");
});

test("only the chosen detected path is checked, with minimum and installed version visible", async () => {
  const [row] = toolRows(inventory, [], null);
  const check = async (command, args) => {
    assert.equal(command, "check_tool_version");
    assert.deepEqual(args, {target: "python", path: "python", ticket:7});
    return {version:"3.11.9", supported:false};
  };
  assert.deepEqual(await versionStatus(check, row, "python", 7),
    {supported:false, text:"3.11.9 · Below minimum 3.12.0"});
  await assert.rejects(versionStatus(assert.fail, row, "other"), /detected/);
});

test("native validation sends unsaved sources and preserves compiler errors", async () => {
  const [row] = toolRows(inventory, ["python"], "python");
  const sources = () => ({"main.uc":"changed", "lib.uc":"unsaved"});
  const context = () => ({targets:["python"], root:"demo", sources});
  const check = async (name, args) => {
    assert.equal(name, "validate_generated");
    assert.deepEqual(args, {target:"python", path:"python3", overrides:sources(), ticket:7});
    return {success:false, detail:"main.py:42 invalid syntax"};
  };
  const result = await nativeStatus(check, row, "python3", context, 7);
  assert.equal(result.success, false);
  assert.match(result.text, /main.py:42/);
  assert.equal(result.origin, null);
});

test("native jump checks the UC snapshot, path and UTF-16 position", async () => {
  const text = 'fn main() {\r\n /* 🌱 */ print("text");\r\n}';
  const state = EditorState.create({doc:text});
  const source = {path:"main.uc", kind:"source", text};
  const context = () => ({root:"project", targets:["python"], sources:() => ({"main.uc":text})});
  const result = await nativeStatus(async () => ({
    success:false, detail:"syntax error",
    origin:{path:source.path, line:1, character:" /* 🌱 */ ".length, hash:recoveryContentHash(text)},
  }), inventory[0], "python", context, 1);
  assert.equal(result.origin.root, "project");
  assert.equal(result.origin.target, "python");
  assert.equal(nativeOffset(state, source, result.origin), state.doc.toString().indexOf("print"));
  assert.equal(nativeOffset(state, {...source, path:"other.uc"}, result.origin), null);
  assert.equal(nativeOffset(state, {...source, text:text+" "}, result.origin), null);
  assert.equal(nativeOffset(state, source, {...result.origin, line:99}), null);
});

test("native validation rejects stale results and unconfigured targets", async () => {
  const [row] = toolRows(inventory, ["rust"], "rust");
  let text = "old";
  const context = () => ({targets:["rust"], root:"demo", sources:() => ({"main.uc":text})});
  await assert.rejects(nativeStatus(async () => {
    text = "new";
    return {success:true, count:1};
  }, row, "rustc", context), /changed/);
  await assert.rejects(nativeStatus(assert.fail, row, "rustc", () => ({targets:[]})), /Refresh/);
});

test("cancelling while reserving never starts validation or sends two stops", async () => {
  let issue;
  const calls = [];
  const jobs = validationJobs((name, args) => {
    calls.push([name, args]);
    if (name === "begin_validation") return new Promise(resolve => { issue = resolve; });
  }, assert.fail);
  const job = jobs.start({target:"rust"}, "rustc");
  job.cancel();
  job.cancel();
  issue(3);
  assert.equal(await job.done, null);
  assert.deepEqual(calls, [["begin_validation",{target:"rust"}],["cancel_validation",{target:"rust",ticket:3}]]);
});

test("a failed stop request cannot report successful cancellation", async () => {
  const jobs = validationJobs(async name => {
    if (name === "begin_validation") return 7;
    assert.equal(name, "cancel_validation");
    throw new Error("offline");
  }, assert.fail);
  const job = jobs.start(inventory[0], "python");
  job.cancel();
  await assert.rejects(job.done, /Could not confirm cancellation: Error: offline/);
});

test("shutdown awaits running checks and ignores late successful results", async () => {
  const pending = [];
  const stopped = [];
  const jobs = validationJobs(async (name, args) => {
    if (name === "begin_validation") return 1;
    if (name === "cancel_validation") return stopped.push(args.target);
    return new Promise(resolve => pending.push(resolve));
  }, () => ({targets:["python","rust"], sources:() => ({}), root:"demo"}));
  const a = jobs.start(inventory[0], "python");
  const b = jobs.start(inventory[2], "rustc");
  await Promise.resolve();
  assert.equal(pending.length, 2);
  let finished = false;
  const closing = jobs.stop().then(() => { finished = true; });
  await Promise.resolve();
  assert.equal(finished, false);
  assert.deepEqual(stopped, ["python","rust"]);
  for (const finish of pending) finish({success:true, count:1});
  await closing;
  assert.equal(await a.done, null);
  assert.equal(await b.done, null);
});

test("shutdown cancels a running version probe and waits for process exit", async () => {
  const probe = Promise.withResolvers();
  const calls = [];
  const jobs = validationJobs(async (command, args) => {
    calls.push([command,args]);
    if (command === "begin_validation") return 11;
    if (command === "check_tool_version") return probe.promise;
    assert.equal(command, "cancel_validation");
    return true;
  }, assert.fail);
  const check = jobs.version(inventory[0], "python");
  await Promise.resolve();
  let closed = false;
  const stop = jobs.stop().then(() => { closed = true; });
  check.cancel();
  await Promise.resolve();
  assert.equal(closed, false);
  assert.deepEqual(calls, [
    ["begin_validation",{target:"python"}],
    ["check_tool_version",{target:"python", path:"python", ticket:11}],
    ["cancel_validation",{target:"python", ticket:11}],
  ]);
  probe.resolve({version:"3.12.0",supported:true});
  await stop;
  assert.equal(await check.done, null);
});

test("opening and closing during a scan never starts version checks or paints stale rows", async () => {
  const list = {replaceChildren(){ this.textContent = ""; }};
  const dialog = {querySelector:id => id === "#tool-list" ? list : {},
    showModal(){ this.open = true; }, close(){ this.open = false; this.onclose(); }};
  const calls = [];
  const open = toolchainDialog(dialog, async command => { calls.push(command); return inventory; }, assert.fail);
  const pending = open();
  dialog.close();
  await pending;
  assert.deepEqual(calls, ["find_toolchains"]);
  assert.equal(list.textContent, "");
});
