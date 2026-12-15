import test from "node:test";
import assert from "node:assert/strict";
import {history, undo, redo} from "@codemirror/commands";
import {SourceDocument} from "../src/source-document.js";
import {applyRelated, relatedEdits, relatedHistory} from "../src/project-edits.js";
import {constructorEdits, initialValue} from "../src/model-edit.js";
import {EditorState, Text} from "@codemirror/state";
import {declaration, modelInsertion} from "../src/model-edit.js";

const owner = {name:"Order",line:1,closeLine:4,closeColumn:1,fields:[{name:"items",line:2}]};
const models = [owner,{name:"Product",fields:[]}];
const insert = (source, model, code) => {
  const doc = Text.of(source.split("\n"));
  const edit = modelInsertion(doc,model,code);
  return source.slice(0,edit.from)+edit.insert+source.slice(edit.from);
};

test("model additions preserve unrelated code and allow typed relationships", () => {
  const code = declaration(models,null,"Stock","entries","Product",true);
  assert.equal(code,"model Stock {\n    entries: Array<Product>\n}");
  assert.equal(insert("",null,code),code+"\n");
  assert.equal(insert("fn main() {} // keep",null,code),"fn main() {} // keep\n\n"+code+"\n");
  assert.equal(insert("fn main() {}\n",null,code),"fn main() {}\n\n"+code+"\n");
});

test("append fields at checked brace positions, keeping comments and indentation", () => {
  const code = declaration(models,owner,"","quantity","Int",false);
  const old = "model Order {\n\titems: Array<Product> // }\n\t// keep\n} // end";
  assert.equal(insert(old,owner,code),old.replace("} // end","\tquantity: Int\n} // end"));
  const inline = "model Order { items: Array<Product> /* 🌿 */ }";
  const single = {...owner,fields:[{line:1}],closeLine:1,closeColumn:Array.from(inline).length};
  assert.equal(insert(inline,single,code),inline.slice(0,-1)+"\n    quantity: Int\n}");
  assert.throws(() => insert(inline,{...single,closeColumn:2},code),/changed/);
});

test("reject duplicate names, injection and unavailable types before requesting validation", () => {
  assert.throws(() => declaration(models,null,"Order","name","String",false),/already/);
  assert.throws(() => declaration(models,owner,"","items","String",false),/already/);
  for (const bad of ["", " a","a;", "x\nfn main() {}", "9x", "x: String"]) {
    assert.throws(() => declaration(models,null,bad,"field","String",false));
    assert.throws(() => declaration(models,owner,"",bad,"Bool",false));
  }
  assert.throws(() => declaration(models,owner,"","tags","Unknown",true));
});

test("initial values follow declared order and preserve literal strings and i64", () => {
  const types = [{name:"Row",fields:[{name:"id",type:"Int"},{name:"tags",type:"Array<String>"}]}];
  const input = JSON.stringify([{tags:['")', "a\nb"],id:"9223372036854775807"}]);
  assert.equal(initialValue(types,"Row",true,input),'[Row(9223372036854775807, ["\\")", "a\\nb"])]');
  assert.equal(initialValue(types,"Float",false,"2"),"2.0");
  assert.equal(initialValue(types,"Bool",false,"false"),"false");
  assert.throws(() => initialValue(types,"Int",false,"9223372036854775807"));
  assert.throws(() => initialValue(types,"String",false,"print(1)"));
  assert.throws(() => initialValue(types,"Row",false,'{"id":1}'));
  assert.throws(() => initialValue(types,"Row",false,'{"id":1,"tags":[],"extra":false}'));
});

test("scalar locations convert to UTF16 in nested calls with CRLF", () => {
  const source = 'x\r\nA(B("😀"))';
  const sites = [{line:2,column:9},{line:2,column:8}];
  assert.deepEqual(constructorEdits(source,sites,"0"),[{from:11,insert:", 0"},{from:12,insert:", 0"}]);
  assert.throws(() => constructorEdits(source,[{line:2,column:7}],"0"));
});

test("constructor buffers follow undo and redo, and reject stale batches", () => {
  const entry = new SourceDocument("call.uc","A(1)");
  const documents = new Map([[entry.key,entry]]);
  const edit = {entry,before:entry.text,after:"A(1, true)"};
  let state = EditorState.create({doc:"model A { x: Int }",extensions:[history(),relatedHistory]});
  const dispatch = tr => {
    state = tr.state;
    for (const effect of tr.effects) if (effect.is(relatedEdits)) assert.ok(applyRelated(documents,effect.value));
  };
  dispatch(state.update({changes:{from:16,insert:" flag: Bool"},effects:relatedEdits.of([edit])}));
  assert.equal(entry.text,edit.after);
  assert.ok(undo({state,dispatch}));
  assert.equal(entry.text,edit.before);
  assert.equal(entry.dirty,false);
  assert.ok(redo({state,dispatch}));
  assert.equal(entry.text,edit.after);
  const closed = new SourceDocument("other.uc","");
  assert.equal(applyRelated(documents,[{entry,before:edit.after,after:""}, {entry:closed,before:"",after:"x"}]),false);
  assert.equal(entry.text,edit.after);
});
