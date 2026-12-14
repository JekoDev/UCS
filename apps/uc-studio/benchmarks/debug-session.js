// Run from the repository root with explicit Python and UC compiler paths.
import {spawn} from "node:child_process";
import {once} from "node:events";
import {resolve} from "node:path";
import assert from "node:assert/strict";
import {DebugClient} from "../src/debug-client.js";

const [python, compiler] = process.argv.slice(2);
if (!python || !compiler) throw Error("Expected Python and UC compiler paths");
const path = resolve("examples/hello.uc");
const child = spawn(python, ["-I", "-S", "scripts/uc_dap.py", "--compiler", compiler, path],
  {windowsHide:true, stdio:["pipe","pipe","inherit"]});
const exited = once(child, "close");
const timer = setTimeout(() => child.kill(), 20000);
const states = [];
let buffer = Buffer.alloc(0), output = "", sources;
const client = new DebugClient(message => {
  const body = Buffer.from(JSON.stringify(message));
  child.stdin.write(Buffer.concat([Buffer.from("Content-Length: " + body.length + "\r\n\r\n"), body]));
}, event => {
  if (event.type === "output") output += event.text;
  if (event.type === "sources") sources = event.sources;
  if (event.type === "state") states.push(event);
});
child.stdin.on("error", error => client.close(error.message));
child.on("close", () => client.close("Early adapter exit"));
child.stdout.on("data", chunk => {
  buffer = Buffer.concat([buffer, chunk]);
  while (buffer.length) {
    const end = buffer.indexOf("\r\n\r\n");
    if (end < 0) return;
    const length = Number(buffer.subarray(0, end).toString().split(":")[1]);
    assert.ok(Number.isSafeInteger(length) && length > 0);
    const next = end + 4 + length;
    if (next > buffer.length) return;
    client.receive(JSON.parse(buffer.subarray(end + 4, next)));
    buffer = buffer.subarray(next);
  }
});

async function until(phase) {
  while (client.phase !== phase && client.phase !== "closed") {
    await new Promise(resolve => setTimeout(resolve, 5));
  }
  assert.equal(client.phase, phase, JSON.stringify(states));
  assert.equal(states.at(-1).error, undefined);
}

try {
  await client.launch();
  await until("stopped");
  assert.equal(states.at(-1).reason, "entry");
  assert.match(await client.source(sources.at(-1).sourceReference), /def _uc_fn_/);
  const points = await client.setBreakpoints({path}, [{line:9, condition:"index == 1"}]);
  assert.equal(points[0].verified, true);
  await client.resume();
  await until("stopped");
  assert.equal(states.at(-1).reason, "breakpoint");
  const [main] = await client.stack();
  assert.equal(main.line, 9);
  assert.equal(await client.watch(main.id, "index"), "1");
  await client.resume("stepIn");
  await until("stopped");
  const frames = await client.stack();
  assert.deepEqual(frames.map(f => f.name), ["greet", "main"]);
  const locals = await client.locals(frames[0].id);
  assert.equal(locals.find(v => v.name === "name").value, "'LeafyPaw'");
  await client.resume();
  await until("closed");
  assert.equal(states.at(-1).exitCode, 0);
  assert.equal(output, "Hello, LeafyPaw\nHello, LeafyPaw\n");
  assert.equal((await exited)[0], 0);
  console.log("Verified UC Studio client with the Python adapter and compiler");
} finally {
  clearTimeout(timer);
  if (child.exitCode === null) child.kill();
}
