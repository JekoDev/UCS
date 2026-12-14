import assert from "node:assert/strict";
import test from "node:test";
import { createWindowCloseHandler } from "../src/window-close.js";

function fixture(choice, overrides = {}) {
  const calls = [];
  const handler = createWindowCloseHandler({
    busy: () => false,
    notifyQueued: () => calls.push("queued"),
    hideRecovery: () => false,
    restoreRecovery: () => calls.push("restore"),
    ask: () => { calls.push("ask"); return choice; },
    save: () => { calls.push("save"); return true; },
    lock: () => calls.push("lock"),
    flushSession: ({ discardChanges }) => calls.push(discardChanges ? "discard" : "flush"),
    clearRecovery: () => calls.push("clear"),
    destroy: () => calls.push("destroy"),
    resume: (preserve) => calls.push(preserve ? "resume" : "resnapshot"),
    report: (error) => calls.push(error.message),
    ...overrides,
  });
  return { handler, calls };
}

for (const [choice, expected] of [
  ["cancel", ["ask"]],
  ["continue", ["ask", "lock", "flush", "clear", "destroy"]],
  ["save", ["ask", "save", "lock", "flush", "clear", "destroy"]],
  ["discard", ["ask", "lock", "discard", "clear", "destroy"]],
]) {
  test("close decision: " + choice, async () => {
    const { handler, calls } = fixture(choice);
    await handler.request();
    assert.deepEqual(calls, expected);
    assert.equal(handler.pending, false);
  });
}

for (const quit of [true, false]) {
  test("recovery cleanup failure requires a separate exit decision, quit=" + quit, async () => {
    const decision = Promise.withResolvers();
    const { handler, calls } = fixture("discard", {
      clearRecovery() { throw new Error("locked"); },
      confirmKeepRecovery(error, choice) {
        calls.push([error.message, choice]);
        return decision.promise;
      },
    });
    const closing = handler.request();
    await new Promise(resolve => setTimeout(resolve, 0));
    await handler.request();
    assert.deepEqual(calls, ["ask", "lock", "discard", ["locked", "discard"]]);
    decision.resolve(quit);
    await closing;
    assert.equal(calls.at(-1), quit ? "destroy" : "resnapshot");
    assert.equal(handler.pending, false);
  });
}

test("a failed source save cannot be bypassed by the recovery cleanup decision", async () => {
  const {handler, calls} = fixture("save", {
    save: async () => { throw new Error("source write failed"); },
    confirmKeepRecovery: () => true,
  });
  await handler.request();
  assert.deepEqual(calls, ["ask", "source write failed"]);
});

test("failed save keeps buffers and restores an interrupted recovery prompt", async () => {
  const { handler, calls } = fixture("save", { hideRecovery: () => true, save: () => false });
  await handler.request();
  assert.deepEqual(calls, ["ask", "restore"]);
});

test("closing with an unanswered recovery prompt preserves the snapshot", async () => {
  const { handler, calls } = fixture("continue", { hideRecovery: () => true });
  await handler.request();
  assert.deepEqual(calls, ["ask", "lock", "flush", "destroy"]);
});

test("failed native close resumes editing and recovery", async () => {
  const { handler, calls } = fixture("discard", {
    destroy: async () => { throw new Error("denied"); },
  });
  await handler.request();
  assert.deepEqual(calls, ["ask", "lock", "discard", "clear", "resnapshot", "denied"]);
  assert.equal(handler.pending, false);
});

test("busy and repeated requests share one decision until the prompt settles", async () => {
  let busy = true;
  const decision = Promise.withResolvers();
  const { handler, calls } = fixture(decision.promise, { busy: () => busy });
  await handler.request();
  await handler.request();
  assert.equal(handler.pending, true);
  busy = false;
  handler.whenIdle();
  handler.whenIdle();
  await new Promise(resolve => setTimeout(resolve, 0));
  await handler.request();
  assert.deepEqual(calls, ["queued", "ask"]);
  assert.equal(handler.pending, true);
  decision.resolve("cancel");
  await decision.promise;
  assert.equal(handler.pending, false);
});
