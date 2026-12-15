import test from "node:test";
import assert from "node:assert/strict";
import { directDebugTransport } from "../src/direct-debug.js";

function fixture() {
  const events = [], sent = [];
  let feed, done;
  const session = directDebugTransport(async (command,args) => {
    sent.push({command,args});
    if (command === "watch_direct") {
      if (args.frame !== 0) throw Error("Unavailable");
      return "5";
    }
    if (command === "debug_direct") {
      feed = args.progress;
      return new Promise(resolve => { done = resolve; });
    }
  },fn => fn,event => events.push(event));
  const finished = session.start({id:9,workspace:"sample",target:"rust",selected:"case",overrides:{}});
  feed({type:"sources",sources:[{path:"a.uc",text:"first\nsecond",lines:[1]}]});
  let stop = 0;
  const pause = () => feed({type:"stopped",stop:++stop,reason:"entry",output:"hello",frames:[
    {path:"a.uc",line:1,id:0,locals:[{name:"x",value:"5"}]},
    {path:"a.uc",line:2,id:1,locals:[]},
  ]});
  pause();
  return {session,client:session.client,events,sent,finished,done,pause};
}

test("direct debugging keeps watches and breakpoints bound to the paused UC snapshot", async () => {
  const {client,events,sent,done,finished} = fixture();
  assert.equal(sent[0].args.test,"case");
  const frames = await client.stack();
  assert.equal(await client.source(frames[0].source.sourceReference),"first\nsecond");
  assert.equal(await client.watch(0,"x"),"5");
  await assert.rejects(client.watch(1,"x"),/Unavailable/);
  const responses = await client.setBreakpoints(frames[0].source,[
    {line:1,condition:"x == 5"},{line:2,condition:""},
  ]);
  assert.deepEqual(responses.map(r => r.verified),[true,false]);
  await client.resume("stepOut");
  assert.deepEqual(sent.at(-1),{command:"control_direct",args:{id:9,mode:"stepOut",
    points:[{path:"a.uc",line:1,condition:"x == 5"}]}});
  await assert.rejects(client.locals(0),/expired/);
  await client.pause();
  assert.equal(sent.at(-1).args.mode,"pause");
  done({output:"done"});
  await finished;
  assert.equal(client.phase,"closed");
  assert.equal(events.at(-1).exitCode,0);
  assert.deepEqual(events.filter(e => e.type==="output").map(e => e.text),["hello","done"]);
});

test("stopping releases the reviewed ticket once and drops late messages", async () => {
  const {session,events,sent,pause,done,finished} = fixture();
  await session.stop();
  await session.stop();
  const length = events.length;
  pause();
  done({error:"late"});
  await finished;
  assert.equal(events.length,length);
  assert.deepEqual(sent.filter(e => e.command==="cancel_direct"),[{command:"cancel_direct",args:{id:9}}]);
});

test("Pause cannot overtake Continue when IPC replies are delayed", async () => {
  const calls = [];
  let release, receive;
  const session = directDebugTransport(async (command,args) => {
    if (command==="debug_direct") {
      receive = args.progress;
      return new Promise(() => {});
    }
    if (command==="control_direct") {
      calls.push(args.mode);
      if (args.mode==="continue") await new Promise(resolve => { release = resolve; });
    }
  },fn=>fn,()=>{});
  void session.start({id:3,workspace:"app",target:"python",overrides:{}});
  receive({type:"stopped",reason:"entry",frames:[]});
  const running = session.client.resume("continue");
  const pausing = session.client.pause();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(calls,["continue"]);
  release();
  await Promise.all([running,pausing]);
  assert.deepEqual(calls,["continue","pause"]);
  await session.stop();
});

test("watches reject stale answers across consecutive pauses", async () => {
  const {client,sent,pause,done,finished} = fixture();
  const result = client.watch(0,"items[i].id");
  assert.deepEqual(sent.at(-1),{command:"watch_direct",args:{id:9,stop:1,frame:0,expression:"items[i].id"}});
  pause();
  await assert.rejects(result,/expired/);
  done({});
  await finished;
});
