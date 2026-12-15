import test from "node:test";
import assert from "node:assert/strict";
import { directRunner, sameRequest } from "../src/direct-run.js";

test("direct UC review is bound to the workspace, target and every draft", () => {
  const request = {workspace:"A",target:"rust",overrides:{"a.uc":"a","b.uc":"b"}};
  assert.ok(sameRequest(request,{...request,overrides:{"b.uc":"b","a.uc":"a"}}));
  for (const patch of [{workspace:"B"},{target:"python"},{overrides:{}},
    {overrides:{"a.uc":"a","b.uc":"new"}},{overrides:{"a.uc":"a","c.uc":"b"}}])
    assert.ok(!sameRequest(request,{...request,...patch}));
  assert.ok(!sameRequest(request,null));
});

test("closing and reopening serializes native reviews and discards late results", async t => {
  const elements = new Map();
  const element = id => {
    if (!elements.has(id)) elements.set(id,{
      open:false, items:[], showModal(){ this.open = true; }, close(){ this.open = false; },
      add(item){ this.items.push(item); }, replaceChildren(){ this.items.length = 0; },
    });
    return elements.get(id);
  };
  const globals = {document:globalThis.document,Option:globalThis.Option};
  globalThis.document = {getElementById:element};
  globalThis.Option = class { constructor(text){ this.text = text; } };
  t.after(() => Object.assign(globalThis,globals));
  const queue = [], cancelled = [];
  const runner = directRunner(async (command,args) => {
    if (command === "cancel_direct") return cancelled.push(args.id);
    assert.equal(command,"review_direct");
    return new Promise(resolve => queue.push(resolve));
  },() => ({workspace:"app",target:"rust",overrides:{}}));
  const flush = () => new Promise(resolve => setImmediate(resolve));
  runner.open();
  await flush();
  assert.equal(queue.length,1);
  void runner.close();
  runner.open();
  await flush();
  assert.equal(queue.length,1);
  queue.shift()({id:1,tests:["old"]});
  await flush();
  assert.deepEqual(cancelled,[1]);
  assert.equal(queue.length,1);
  queue.shift()({id:2,tests:["fresh"]});
  await flush();
  assert.deepEqual(element("direct-entry").items.map(item => item.text),["main","@test fresh"]);
  await runner.close();
  assert.deepEqual(cancelled,[1,2]);
});
