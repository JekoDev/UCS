import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import test from "node:test";
import {runInNewContext} from "node:vm";

const script = readFileSync(new URL("../crates/uc-cli/src/web_ui.js", import.meta.url), "utf8");

function harness(fetch, fields = [], body) {
  const controls = {form: {fields}, button: {disabled:false}, output: {dataset:{}}};
  if (body !== undefined) controls.textarea = {value:body};
  const card = {
    dataset: {route:"/api/test",method:body === undefined ? "GET" : "POST"},
    querySelector: name => controls[name],
    addEventListener(name, fn) { assert.equal(name,"submit"); this.handle = fn; }
  };
  let timer;
  runInNewContext(script, {
    document: {querySelectorAll: () => [card]},
    fetch, URLSearchParams, AbortController,
    FormData: class { constructor(form) { return form.fields; } },
    setTimeout(fn, delay) { assert.equal(delay,15000); timer = fn; return 1; },
    clearTimeout(id) { assert.equal(id,1); timer = null; }
  });
  return {
    ...controls, timer: () => timer,
    submit() {
      let prevented = false;
      const request = card.handle({preventDefault() { prevented = true; }});
      assert.ok(prevented);
      return request;
    }
  };
}

test("forms encode exact keys and render untrusted responses as plain text", async () => {
  const message = "<b>maple</b>";
  const ui = harness(async (url, options) => {
    assert.equal(url, "/api/test?action=A%26B+%F0%9F%8C%BF&submit=");
    assert.equal(options.redirect, "error");
    return {ok:true, json: async () => ({message})};
  }, [["action","A&B 🌿"],["submit",""]]);
  await ui.submit();
  assert.equal(ui.output.textContent,message);
  assert.equal(ui.output.innerHTML,undefined);
  assert.equal(ui.output.dataset.state,"success");
  assert.equal(ui.timer(),null);
});

test("JSON forms send the original body without putting it into the URL", async () => {
  const body = '{"name":"X&Y","name":"duplicate"}';
  const ui = harness(async (url, options) => {
    assert.equal(url, "/api/test");
    assert.equal(options.method, "POST");
    assert.equal(options.body, body);
    assert.equal(options.headers["Content-Type"], "application/json");
    return {ok:false,status:400};
  }, [], body);
  await ui.submit();
  assert.equal(ui.output.textContent,"Request failed (HTTP 400).");
  assert.equal(ui.button.disabled,false);
});

test("nested model responses render JSON as text", async () => {
  for (const message of [{items:[{name:"<b>unsafe</b>",id:"9223372036854775807"}]}, [], [{ok:true}]]) {
    const ui = harness(async () => ({ok:true,json:async()=>({message})}));
    await ui.submit();
    assert.equal(ui.output.textContent, JSON.stringify(message, null, 2));
    assert.equal(ui.output.innerHTML, undefined);
  }
});

test("zero-parameter forms suppress duplicate submits and recover after timeout", async () => {
  let calls = 0;
  const ui = harness((url,{signal}) => {
    assert.equal(url,"/api/test");
    calls++;
    return new Promise((_,reject) => signal.addEventListener("abort", reject));
  });
  const request = ui.submit();
  assert.equal(ui.output.dataset.state,"pending");
  await ui.submit();
  assert.equal(calls,1);
  ui.timer()();
  await request;
  assert.equal(ui.output.textContent,"Request timed out.");
  assert.equal(ui.button.disabled,false);
  assert.equal(ui.timer(),null);
});

test("HTTP, malformed and network errors leave the form reusable", async () => {
  const answers = [{ok:false,status:400}, {ok:true,json:async()=>({})}, null, {ok:true,json:async()=>({message:""})}];
  const ui = harness(async () => {
    const answer = answers.shift();
    if (!answer) throw new Error("offline");
    return answer;
  });
  for (const state of ["error","error","error","success"]) {
    await ui.submit();
    assert.equal(ui.output.dataset.state,state);
    assert.equal(ui.button.disabled,false);
    assert.equal(ui.timer(),null);
  }
  assert.equal(ui.output.textContent,"Empty response");
});
