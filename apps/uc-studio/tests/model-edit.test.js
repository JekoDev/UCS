import test from "node:test";
import assert from "node:assert/strict";
import {Text} from "@codemirror/state";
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
