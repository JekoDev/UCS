import test from "node:test";
import assert from "node:assert/strict";
import { attachSource } from "../src/chat-files.js";
import { prepareMessages } from "../src/local-chat.js";

function fixture() {
  const project = {root:"C:/private/project", sources:["src/main.uc","src/second.uc"], buffer:() => "// draft"};
  return {workspace:() => project,root:project.root,path:project.sources[0],files:[],read:async () => "// saved"};
}

test("only explicit source snapshots appear in the question", async () => {
  const args = fixture();
  const saved = await attachSource(args);
  const files = await attachSource({...args, path:"src/second.uc",files:saved,editor:true,
    read:() => assert.fail("unexpected disk access")});
  args.workspace().buffer = () => "// later";
  assert.deepEqual(files,[
    {path:"src/main.uc",origin:"disk",text:"// saved"},
    {path:"src/second.uc",origin:"editor",text:"// draft"},
  ]);
  const input = {mode:"ask",question:"Compare",selection:null,turns:[]};
  const [message] = prepareMessages({...input,files});
  assert.equal(message.content,"Compare\n\nUC files (JSON):\n"+JSON.stringify(files));
  assert.equal(prepareMessages({...input,turns:[{content:message.content,answer:"ok"}]})[0].content,"Compare");
});

test("reject nonmembers, duplicate attachments, unavailable buffers and workspace changes", async () => {
  const args = fixture();
  for (const path of ["../main.uc","other.uc","C:/private/project/src/main.uc"])
    await assert.rejects(attachSource({...args,path,read:() => assert.fail("unexpected read")}),/changed/);
  const files = await attachSource(args);
  await assert.rejects(attachSource({...args,files}),/previous snapshot/);
  args.workspace().buffer = () => undefined;
  await assert.rejects(attachSource({...args,editor:true}),/changed/);
  await assert.rejects(attachSource({...args,read:async () => {
    args.workspace().root = "another";
    return "// wrong";
  }}),/changed/);
});

test("limit count and encoded size across all attachment snapshots", async () => {
  const args = fixture();
  await assert.rejects(attachSource({...args,files:Array.from({length:8},(_,i) => ({path:i+".uc"}))}),/eight/);
  const files = await attachSource({...args,read:async () => "é".repeat(22000)});
  await assert.rejects(attachSource({...args,files,path:"src/second.uc",read:async () => "\n".repeat(12000)}),/64 KiB/);
});
