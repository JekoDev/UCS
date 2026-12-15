import test from "node:test";
import assert from "node:assert/strict";
import { projectContext } from "../src/chat-project.js";
import { prepareMessages } from "../src/local-chat.js";

function fixture(choices) {
  const sources = ["src/main.uc","src/item.uc"];
  const project = {sources, root:"private", logs:"sensitive", target:"python",targets:["python","javascript"],
    framework:"flask",split:"function",outputs:[{contents:"secret"}]};
  const workspace = {project,target:"javascript",dirty:() => ({"src/item.uc":"private"})};
  const field = {name:"count",type:"Int",line:42,hash:"secret"};
  const graph = {
    hashes:{"src/main.uc":"secret","src/item.uc":"secret"}, imports:[sources],
    functions:[{path:sources[0],name:"main",hash:"secret"},{path:sources[1],name:"item"}],calls:[[1],[]],
    models:[{name:"Item",fields:[field],path:sources[1]}],
    routes:[{path:"/items",handler:1,method:"POST",parameters:[field],result:"Item",usesDatabase:true,writesDatabase:false}],
  };
  return {choices, workspace:() => workspace,graph:async () => graph};
}

test("no context performs no lookup, settings use only the target configuration", async () => {
  assert.equal(await projectContext({choices:{buffers:true}}),null);
  const args = fixture({settings:true,buffers:true});
  args.graph = () => assert.fail("unexpected analysis");
  args.workspace().dirty = () => assert.fail("unexpected editor read");
  assert.deepEqual(await projectContext(args),{target:"javascript",settings:{
    targets:["python","javascript"],framework:"flask",split:"function"}});
});

test("saved call graph shares relative UC paths and resolved calls without bodies or hashes", async () => {
  const args = fixture({functions:true});
  args.workspace().dirty = () => assert.fail("unexpected editor read");
  const graph = args.graph;
  args.graph = input => { assert.deepEqual(input,{target:"javascript",overrides:{}}); return graph(); };
  const project = await projectContext(args);
  assert.deepEqual(project,{target:"javascript",origin:"disk",sources:["src/main.uc","src/item.uc"],
    imports:[["src/main.uc","src/item.uc"]],functions:[
      {path:"src/main.uc",name:"main",calls:["item"]},{path:"src/item.uc",name:"item",calls:[]}]});
  const [message] = prepareMessages({project,mode:"ask",question:"Inspect",selection:null,turns:[]});
  assert.equal(message.content,"Inspect\n\nUC project (JSON):\n"+JSON.stringify(project));
});

test("model and route opt-ins share only their own typed metadata", async () => {
  const models = await projectContext(fixture({models:true}));
  const field = {name:"count",type:"Int"};
  assert.deepEqual(models,{target:"javascript",origin:"disk",models:[{name:"Item",fields:[field]}]});
  const args = fixture({routes:true,buffers:true});
  const graph = args.graph;
  args.graph = input => { assert.deepEqual(input.overrides,{"src/item.uc":"private"}); return graph(); };
  assert.deepEqual(await projectContext(args),{target:"javascript",origin:"disk + unsaved UC",routes:[
    {path:"/items",handler:"item",method:"POST",parameters:[field],result:"Item",usesDatabase:true,writesDatabase:false}]});
});

test("reject stale graph, target, source paths or unsaved buffers", async () => {
  for (const change of [(w,g) => delete g.hashes["src/main.uc"], w => w.target = "python",
    w => w.project = {...w.project}, w => w.dirty = () => ({}),
    (w,g) => g.functions[0].path = "C:/private.uc", (w,g) => g.imports[0] = ["../other.uc","src/item.uc"]]) {
    const args = fixture({functions:true,buffers:true});
    const graph = await args.graph();
    args.graph = async () => { change(args.workspace(),graph); return graph; };
    await assert.rejects(projectContext(args),/changed/);
  }
});

test("reject overlarge context instead of truncating the analysis", async () => {
  const args = fixture({models:true});
  (await args.graph()).models[0].name = "é".repeat(33000);
  await assert.rejects(projectContext(args),/64 KiB/);
});
