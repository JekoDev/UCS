import test from "node:test";
import assert from "node:assert/strict";
import { mergeDiskStatus, outputPoller } from "../src/output-watch.js";

const project = () => ({
  plan_valid:true, output_watch:12, outputs:[{path:"file.py", contents:"live", status:"managed"}],
  obsolete:[], reverse_checkpoint:false,
});
const hint = {
  revision:1, reverse_checkpoint:true,
  outputs:[{path:"file.py", contents:"wrong", status:"conflict", conflict:"edited"}],
};

test("updates only ownership data and leaves preview text and identity intact", () => {
  const snapshot = project();
  const output = snapshot.outputs[0];
  assert.ok(mergeDiskStatus(snapshot, hint));
  assert.equal(snapshot.outputs[0], output);
  assert.equal(output.contents, "live");
  assert.equal(output.status, "conflict");
  assert.equal(snapshot.reverse_checkpoint, true);
});

test("incompatible disk plans cannot partially patch the current plan", () => {
  for (const change of [{refresh:true}, {...hint, obsolete:[{path:"old.py"}]},
    {...hint, outputs:[{path:"other.py"}]}, {...hint, outputs:[]}]) {
    const snapshot = project();
    assert.equal(mergeDiskStatus(snapshot, change), false);
    assert.deepEqual(snapshot, project());
  }
});

test("polls serialize and retry a revision ignored during an editor action", async () => {
  const snapshot = project();
  let active = snapshot;
  let resolve;
  const seen = [];
  const messages = [];
  const tick = outputPoller(() => active, args => {
    seen.push(args);
    return new Promise(done => { resolve = done; });
  }, note => messages.push(note));
  const pending = tick();
  await tick();
  assert.equal(seen.length, 1);
  active = null;
  resolve(hint);
  await pending;
  assert.deepEqual(snapshot, project());
  active = snapshot;
  const retry = tick();
  resolve(hint);
  await retry;
  const next = tick();
  resolve(null);
  await next;
  assert.deepEqual(seen.map(x => x.acknowledged), [0,0,1]);
  assert.equal(messages.length, 1);
});

test("ignores late responses after switching projects and stops repeating failures", async () => {
  const first = project();
  let active = first;
  let calls = 0;
  let notices = 0;
  const tick = outputPoller(() => active, async () => {
    if (++calls === 1) {
      active = project();
      return hint;
    }
    throw new Error("expired");
  }, () => notices++);
  await tick();
  assert.deepEqual(first, project());
  assert.deepEqual(active, project());
  await tick();
  await tick();
  assert.equal(calls, 2);
  assert.equal(notices, 1);
  active = project();
  await tick();
  assert.equal(calls, 3);
});
