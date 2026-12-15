import test from "node:test";
import assert from "node:assert/strict";
import { appearance, defaults } from "../src/appearance.js";
import { nextZoom, zoomQueue, zoomSteps } from "../src/interface-zoom.js";

test("old profiles gain 100% without losing their font or theme", () => {
  const { zoom, ...old } = defaults;
  assert.deepEqual(appearance({...old,theme:"light",font:"Mono"}), {...defaults,theme:"light",font:"Mono"});
  for (const invalid of [-1,0,85,101,300,"100",null]) assert.throws(() => appearance({...defaults,zoom:invalid}));
  for (const level of zoomSteps) assert.equal(appearance({...defaults,zoom:level}).zoom, level);
});

test("global steps have bounds and a direct reset", () => {
  assert.equal(nextZoom(80,-1),80);
  assert.equal(nextZoom(200,1),200);
  assert.equal(nextZoom(125,1),150);
  assert.equal(nextZoom(200,0),100);
});

test("a pending zoom finishes before cancel restores the last saved level", async () => {
  const seen = [];
  let release;
  const scale = zoomQueue(factor => {
    seen.push(factor);
    if (factor === 1.25) return new Promise(resolve => { release = resolve; });
  });
  assert.equal(await scale(100),true);
  const started = scale(125);
  await Promise.resolve();
  const skipped = scale(150);
  const cancel = scale(100);
  release();
  assert.deepEqual(await Promise.all([started,skipped,cancel]),[false,false,true]);
  await scale(100);
  assert.deepEqual(seen,[1,1.25,1]);
});

test("failed requests do not block retries and invalid values never reach the native call", async () => {
  let attempts = 0;
  const scale = zoomQueue(() => { if (++attempts === 1) throw Error("unavailable"); });
  await assert.rejects(scale(0),/Unsupported/);
  await assert.rejects(scale(150),/unavailable/);
  assert.equal(await scale(150),true);
  assert.equal(attempts,2);
});
