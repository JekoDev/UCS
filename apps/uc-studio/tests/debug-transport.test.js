import test from "node:test";
import assert from "node:assert/strict";
import {debugTransport} from "../src/debug-transport.js";

function fixture(hook, timeout = 1000) {
  const calls = [], events = [];
  let receive;
  const session = debugTransport(async (command, args) => {
    calls.push({command, args});
    if (hook) await hook(command, args);
    if (command === "reserve_debug") return 17;
    assert.equal(args.ticket, 17);
    if (command === "launch_debug") receive = args.progress;
    if (command === "send_debug") {
      const p = args.packet;
      receive({type:"response", command:p.command, request_seq:p.seq, success:true, body:{sources:[]}});
      if (p.command === "launch") receive({type:"event", event:"initialized"});
    }
  }, receive => receive, event => events.push(event), timeout);
  return {...session, calls, events, emit:message => receive(message)};
}

test("close while reserving cancels only the returned ticket and never launches", async () => {
  const gate = Promise.withResolvers();
  const session = fixture(command => command === "reserve_debug" ? gate.promise : null);
  const started = session.start({});
  const stopped = session.stop();
  await assert.rejects(started, /cancelled/);
  await stopped;
  assert.deepEqual(session.calls.map(c => c.command), ["reserve_debug"]);
  gate.resolve();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(session.calls.map(c => c.command), ["reserve_debug", "stop_debug"]);
});

test("cancel while starting invalidates the ticket before the launch returns", async () => {
  const gate = Promise.withResolvers(), launching = Promise.withResolvers();
  const session = fixture(command => {
    if (command === "launch_debug") {
      launching.resolve();
      return gate.promise;
    }
  });
  const started = session.start({});
  await launching.promise;
  await session.stop();
  await assert.rejects(started, /cancelled/);
  gate.resolve();
  assert.deepEqual(session.calls.map(c => c.command), ["reserve_debug", "launch_debug", "stop_debug"]);
});

test("failure or timeout during startup releases the process", async () => {
  for (const fail of [true, false]) {
    const session = fixture(command => {
      if (command !== "launch_debug") return;
      if (fail) throw Error("Source changed");
      return new Promise(() => {});
    }, 40);
    await assert.rejects(session.start({}), fail ? /Source changed/ : /timed out/);
    assert.equal(session.calls.at(-1).command, "stop_debug");
    assert.equal(session.client.phase, "closed");
  }
});

test("a broken pipe closes the session and late events cannot reach the client", async () => {
  const session = fixture();
  await session.start({workspace:"demo"});
  session.emit({type:"transportClosed"});
  await session.stop();
  const last = session.events.at(-1);
  assert.match(last.error, /unexpectedly/);
  session.emit({type:"event", event:"output", body:{output:"late"}});
  assert.equal(session.events.at(-1), last);
  assert.equal(session.calls.filter(c => c.command === "stop_debug").length, 1);
});

test("startup timeout does not wait for a stalled reservation", {timeout:1000}, async () => {
  const gate = Promise.withResolvers();
  const session = fixture(command => command === "reserve_debug" ? gate.promise : null, 30);
  await assert.rejects(session.start({}), /timed out/);
  await session.stop();
  gate.resolve();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(session.calls.map(c => c.command), ["reserve_debug", "stop_debug"]);
});

test("normal exit and repeated window close perform one native cleanup", async () => {
  const session = fixture();
  await session.start({});
  session.emit({type:"event", event:"exited", body:{exitCode:0}});
  session.emit({type:"event", event:"terminated"});
  await new Promise(resolve => setImmediate(resolve));
  await Promise.all([session.stop(), session.stop()]);
  assert.equal(session.events.at(-1).exitCode, 0);
  assert.equal(session.calls.filter(c => c.command === "stop_debug").length, 1);
});
