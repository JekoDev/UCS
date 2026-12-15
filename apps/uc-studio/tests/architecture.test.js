import test from "node:test";
import assert from "node:assert/strict";
import { graphPage, layout, modelLayout } from "../src/architecture.js";

const project = {sources:["main.uc","lib.uc"],target:"python",split:"function"};
const files = [
  {path:"out/py/main.py",symbol:"entry-point",source:"main.uc",dependencies:["app/start.py"]},
  {path:"out/py/app/start.py",source:"main.uc",symbol:"fn:main:123",dependencies:["lib.py","missing.py"]},
  {path:"out/py/lib.py",source:"lib.uc",symbol:"fn:helper:321"},
  {path:"out/py/uc_manifest.py",symbol:"generated-file-manifest"},
  {path:"out/js/main.cjs",target:"javascript",source:"main.uc",symbol:"entry-point"},
];

test("split graph uses compiler owners and target-relative paths only", () => {
  const owners = graphPage(project,files,"python","generation");
  assert.equal(owners.total,3);
  const graph = layout(owners.rows);
  assert.equal(graph.nodes.length,5);
  assert.equal(graph.edges.length,3);
  const deps = graphPage(project,files,"python","dependencies");
  assert.equal(deps.missing,1);
  assert.deepEqual(deps.rows,[[files[0],files[1]],[files[1],files[2]]]);
  assert.equal(graphPage(project,files,"python","dependencies","HELPER").total,1);
  assert.equal(graphPage(project,files.slice(1),"python","dependencies").total,0);
});

test("call nodes distinguish functions in one source and module imports stay independent", () => {
  const graph = {
    functions:[{path:"main.uc",name:"main"},{path:"main.uc",name:"next"},{path:"lib.uc",name:"helper"}],
    calls:[[1,2],[1,2],[]], imports:[["main.uc","lib.uc"]],
  };
  const page = (mode, filter = "") => graphPage(project, [], "python", mode, filter, 0, graph);
  const calls = layout(page("calls").rows);
  assert.equal(calls.nodes.length,4);
  assert.equal(calls.edges.length,4);
  assert.equal(page("calls","helper").total,2);
  assert.equal(page("calls","NEXT").total,3);
  assert.deepEqual(page("imports").rows,[[{input:true,path:"main.uc"},{input:true,path:"lib.uc"}]]);
  graph.calls = [[],[],[]];
  assert.equal(page("imports").total,1);
  assert.equal(page("calls").total,0);
});

test("workflow shows both exits of a branch with distinct source links", () => {
  const graph = {functions:[{name:"main",path:"main.uc",hash:"abc"}],flow:{index:0,nodes:[
    {label:"if",line:2,column:3,edges:[["true",1],["false",2]]},
    {label:"call print",line:3,column:5,edges:[["next",2]]},
    {label:"exit",line:1,column:4,edges:[]},
  ]}};
  const data = graphPage(project, [], "python","workflow","",0,graph);
  assert.equal(data.total,3);
  const {edges} = layout(data.rows);
  assert.equal(edges[0][0].file.condition,"true");
  assert.equal(edges[1][0].file.condition,"false");
  assert.equal(edges[0][1].file.line,3);
  assert.equal(edges[0][1].file.hash,"abc");
  assert.equal(edges[1][1],edges[2][1]);
  assert.equal(graphPage(project, [], "python","workflow","print",0,graph).total,2);
});

test("single output groups inputs and paginates without dropping links", () => {
  const single = {...project, split:"single",sources:Array.from({length:49},(_,i) => i+".uc")};
  const output = [{path:"main.py"}];
  const first = graphPage(single,output,"python","generation");
  assert.equal(first.pages,2);
  assert.equal(layout(first.rows).nodes.length,49);
  assert.equal(graphPage(single,output,"python","generation","",1).rows[0][0].path,"48.uc");
  assert.equal(graphPage(single,output,"python","generation","48.uc",1).page,0);
});

test("model cards use semantic references, including scalar-only models and field locations", () => {
  const graph = {models:[
    {name:"Product", path:"lib.uc", line:2, column:1, hash:"lib", fields:[
      {name:"name", type:"String", reference:null, line:3, column:5},
    ]},
    {name:"Order", path:"main.uc", line:1, column:1, hash:"main", fields:[
      {name:"first", type:"Product", reference:"Product", many:false, line:2, column:5},
      {name:"others", type:"Array<Product>", reference:"Product", many:true, line:3, column:5},
      {name:"Product", type:"Array<Int>", reference:null, many:true, line:4, column:5},
    ]},
  ]};
  const page = search => graphPage(project, [], "python", "models", search, 0, graph);
  const {rows} = page("");
  assert.equal(rows.length, 4);
  assert.equal(rows[0][2], undefined);
  assert.equal(rows[1][2], rows[0][0]);
  assert.equal(rows[2][2], rows[0][0]);
  assert.equal(rows[3][2], undefined);
  const {groups, height} = modelLayout(rows);
  assert.equal(groups.length, 2);
  assert.ok(groups[0].y + groups[0].height < groups[1].y);
  assert.ok(groups[1].y + groups[1].height < height);
  const [[owner, field, target]] = page("ORDER.others").rows;
  assert.equal(owner.name, "Order");
  assert.deepEqual([field.path, field.line, field.column, field.hash, field.many], ["main.uc",3,5,"main",true]);
  assert.deepEqual([target.path,target.hash], ["lib.uc","lib"]);
  assert.equal(page("Array<").total, 2);
  assert.equal(page("lib.uc").total, 3);
  assert.equal(page("missing").total, 0);
});

test("model pages repeat the header for a large model and cap the export size", () => {
  const graph = {models:[{name:"Large", path:"main.uc", fields:Array.from({length:51},
    (_,index) => ({name:"field" + index, type:"Int", reference:null}))}]};
  const page = index => graphPage(project, [], "python", "models", "", index, graph);
  assert.equal(page(0).rows.length, 48);
  const tail = page(1);
  assert.equal(tail.pages, 2);
  assert.equal(tail.rows.length, 3);
  assert.equal(modelLayout(tail.rows).groups[0].owner.name, "Large");
  assert.equal(tail.rows[0][1].name, "field48");
  assert.equal(page(2).page, 0);
});

test("API routes use bound handlers, body and result declarations, and checked effects", () => {
  const graph = {
    functions:[{name:"helper",path:"other.uc"}, {name:"get",path:"api.uc",line:4,hash:"src"},
      {name:"save",path:"api.uc",line:8,hash:"src"}],
    models:[{name:"Edit",path:"request.uc",line:1,hash:"a"},{name:"Item",path:"data.uc",line:3,hash:"b"}],
    routes:[
      {method:"GET",path:"/api/items",handler:1,parameters:[{name:"prefix",type:"String"}],
        result:"Array<Item>",reference:"Item",usesDatabase:true},
      {method:"POST",path:"/api/save",handler:2,parameters:[{name:"edit",type:"Edit",reference:"Edit"}],
        result:"Item",reference:"Item",usesDatabase:true,writesDatabase:true},
    ],
  };
  const page = (search = "", index = 0) => graphPage(project, [], "python", "routes", search, index, graph);
  assert.equal(page().total,2);
  assert.equal(page("helper").total,0);
  assert.equal(page("prefix").rows[0][2],undefined);
  assert.equal(page("reads db").rows[0][3].name,"Item");
  assert.equal(page("Array<Item>").total,1);
  assert.equal(page("request.uc").total,1);
  const [[route, handler, body, result]] = page("post /api/save").rows;
  assert.equal(route.effect,"May write DB");
  assert.deepEqual([handler.name,handler.line,handler.hash],["save",8,"src"]);
  assert.deepEqual([body.hash,result.hash],["a","b"]);
  assert.ok(handler.input && body.input && result.input);
  graph.routes = Array.from({length:25}, (_,i) => ({...graph.routes[0],path:"/api/"+i}));
  assert.equal(page().rows.length,24);
  assert.equal(page("",1).rows[0][0].path,"/api/24");
});

test("SQLite diagrams follow physical keys and map array storage back to its UC field", () => {
  const graph = {
    models:[
      {name:"Item",path:"item.uc",line:2,column:1,hash:"model",fields:[{name:"name",line:3,column:5}]},
      {name:"List",path:"list.uc",line:5,column:1,hash:"list",fields:[{name:"items",line:6,column:5}]},
    ],
    schema:{tables:[
      {name:"uc_model_Item",model:"Item",columns:[
        {name:"uc$key",primary:1,storage:"INTEGER"}, {name:"name",storage:"TEXT"}]},
      {name:"uc_model_List",model:"List",columns:[{name:"uc$key",primary:1,storage:"INTEGER"}]},
      {name:"uc_array_4_List_items",model:"List",array:"items",columns:[
        {name:"uc$owner",primary:1,storage:"INTEGER",reference:"uc_model_List",cascade:true},
        {name:"uc$position",primary:2,storage:"INTEGER",check:'"uc$position" >= 0'},
        {name:"uc$value",storage:"INTEGER",reference:"uc_model_Item"}]},
    ]},
  };
  const page = search => graphPage(project, [], "python", "sqlite", search, 0, graph);
  assert.equal(page("").total,6);
  assert.equal(page("PK").total,4);
  assert.equal(page("FK").total,2);
  assert.equal(page("CASCADE").total,1);
  assert.equal(page("List.items").total,3);
  assert.equal(page("uc$model").total,0);
  const [[table,field,target]] = page("uc$value").rows;
  assert.equal(table.line,6);
  assert.deepEqual([field.path,field.line,field.column,field.hash],["list.uc",6,5,"list"]);
  assert.deepEqual([target.path,target.line,target.hash],["item.uc",2,"model"]);
  assert.equal(page("uc$position").rows[0][2],undefined);
  assert.equal(page("text").rows[0][1].line,3);
  graph.schema = {error:"ambiguous model"};
  assert.equal(page("").total,0);
});
