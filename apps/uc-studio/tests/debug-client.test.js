import test from "node:test";
import assert from "node:assert/strict";
import {DebugClient} from "../src/debug-client.js";

function fixture(intercept, timeout) {
  const events = [], requests = [];
  const client = new DebugClient(request => {
    requests.push(request);
    if (intercept?.(request, respond, client)) return;
    if (request.command === "launch") client.receive({type:"event", event:"initialized"});
    respond(request, {sources:[], scopes:[{name:"Locals", variablesReference:9}]});
  }, e => events.push(e), timeout);
  function respond(request, body = {}, success = true) {
    client.receive({type:"response", request_seq:request.seq, command:request.command, success, body});
  }
  function stopped() {
    client.receive({type:"event", event:"stopped", body:{threadId:1, reason:"step"}});
  }
  return {client, events, requests, respond, stopped};
}

test("launch can wait for configuration and a stop can precede its acknowledgement", async () => {
  let launch;
  const {client, requests, stopped} = fixture((request, respond) => {
    if (request.command === "launch") {
      launch = request;
      client.receive({type:"event", event:"initialized"});
      return true;
    }
    if (request.command === "configurationDone") {
      stopped();
      respond(launch);
    }
  });
  await client.launch();
  assert.equal(client.phase, "stopped");
  assert.deepEqual(requests.map(r => r.command), ["initialize", "launch", "loadedSources",
    "setExceptionBreakpoints", "configurationDone"]);
  await client.stop();
  assert.equal(client.phase, "closed");
});

test("cleared breakpoints stay cleared after a late verification", async () => {
  const {client, requests, events, respond} = fixture(r => r.command === "setBreakpoints");
  await client.launch();
  const source = {path:"main.uc"};
  const set = client.setBreakpoints(source, [{line:3}]);
  const clear = client.setBreakpoints(source, []);
  respond(requests.at(-1), {breakpoints:[]});
  await clear;
  respond(requests.at(-2), {breakpoints:[{line:3, verified:true}]});
  await set;
  assert.deepEqual(events.filter(e => e.type === "breakpoints").map(e => e.breakpoints), [[]]);
  await client.stop();
});

test("expired frames cannot return values at a later stop", async () => {
  const {client, requests, respond, stopped} = fixture(r => r.command === "evaluate");
  await client.launch();
  stopped();
  const old = client.watch(1, "x");
  const pending = requests.at(-1);
  await client.resume("next");
  stopped();
  respond(pending, {result:"obsolete"});
  await assert.rejects(old, /expired/);
  await client.stop();
});

test("reordered responses resolve by sequence and closing releases outstanding requests", async () => {
  const {client, requests, respond} = fixture(r => r.command === "source");
  await client.launch();
  const first = client.source(1);
  const second = client.source(2);
  respond(requests.at(-1), {content:"second"});
  respond(requests.at(-2), {content:"first"});
  assert.deepEqual(await Promise.all([first, second]), ["first", "second"]);
  const lost = client.source(3);
  client.close("Transport ended");
  await assert.rejects(lost, /Transport ended/);
});

test("a missing handshake, a bad response and a broken transport end startup", async () => {
  const silent = fixture(r => r.command === "launch", 30);
  await assert.rejects(silent.client.launch(), /timed out|did not initialize/);
  const mismatch = fixture((r, reply) => reply({...r, command:"unexpected"}) || true);
  await assert.rejects(mismatch.client.launch(), /Mismatched/);
  const broken = new DebugClient(() => Promise.reject(Error("broken")), () => {});
  await assert.rejects(broken.launch(), /broken/);
});

test("output is bounded and late events cannot repopulate a closed session", async () => {
  const {client, events} = fixture();
  await client.launch();
  const output = {type:"event", event:"output", body:{output:"x".repeat(300000)}};
  client.receive(output);
  client.receive(output);
  const reports = events.filter(e => e.type === "output");
  assert.equal(reports.length, 1);
  assert.match(reports[0].text, /limit reached/);
  await client.stop();
  const count = events.length;
  client.receive({type:"event", event:"stopped", body:{threadId:1}});
  assert.equal(events.length, count);
});
