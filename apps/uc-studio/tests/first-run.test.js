import test from "node:test";
import assert from "node:assert/strict";
import { projectDefaults, preferences } from "../src/first-run.js";

test("new profiles have no location and only accept a supported target and absolute path", () => {
  const clean = {done:false,target:"python",folder:""};
  assert.deepEqual(preferences(),clean);
  for (const folder of [42, "relative", "../other", "C:relative", "/tmp/bad\npath"]) {
    assert.deepEqual(preferences({done:"true",target:"java",folder}),clean);
  }
  for (const folder of ["/work/samples", "D:\\Code\\Examples", "C:/Project Files", "\\\\host\\share"]) {
    const value = {done:true,target:"rust",folder};
    assert.deepEqual(preferences(value),value);
  }
});

test("setup is remembered across profile loads and clearing the folder does not reset the target", () => {
  const data = new Map();
  const storage = () => ({ getItem:k => data.get(k), setItem:(k,v) => data.set(k,v) });
  const create = () => projectDefaults(storage,assert.fail);
  const first = create();
  assert.equal(first.read().done,false);
  first.save({target:"javascript",folder:"/work"});
  const second = create();
  assert.deepEqual(second.read(),{done:true,target:"javascript",folder:"/work"});
  second.save({...second.read(),folder:""});
  assert.deepEqual(create().read(),{done:true,target:"javascript",folder:""});
});

test("skipping does not change the default project or require available storage", () => {
  const warnings = [];
  const profile = projectDefaults(() => { throw Error("not available"); },note => warnings.push(note));
  profile.save(profile.read());
  assert.deepEqual(profile.read(),{done:true,target:"python",folder:""});
  assert.equal(warnings.length,1);
});

test("corrupt settings can be replaced without affecting other profile data", () => {
  const storage = new Map([["ucs.setup.v1","{"],["ucs.locale.v1","de"]]);
  const profile = projectDefaults(() => ({getItem:k=>storage.get(k), setItem:(k,v)=>storage.set(k,v)}),assert.fail);
  assert.equal(profile.read().done,false);
  profile.save({target:"rust",folder:"/uc"});
  assert.equal(storage.get("ucs.locale.v1"),"de");
  assert.equal(JSON.parse(storage.get("ucs.setup.v1")).target,"rust");
});
