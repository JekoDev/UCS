import assert from "node:assert/strict";
import test from "node:test";
import { recentProjects } from "../src/recent-projects.js";

function fixture(initial = null) {
  let value = initial;
  const store = {getItem:() => value, setItem:(_,text) => { value = text; }};
  return {open:() => recentProjects(() => store), persisted:() => value};
}
const project = n => ({root:"C:/work/"+n, name:"App "+n, targets:["python","rust"]});

test("recent projects persist by canonical root, order pins first and search across metadata", () => {
  const local = fixture();
  const recent = local.open();
  for (const n of [1,2,3]) recent.remember(project(n));
  assert.ok(recent.pin(project(1).root));
  recent.remember({...project(2),name:"Current"});
  const loaded = local.open();
  assert.deepEqual(loaded.list().map(row => row.name),["App 1","Current","App 3"]);
  assert.deepEqual(loaded.list("RUST work/2 Curr").map(row => row.root),[project(2).root]);
  assert.ok(loaded.pin(project(1).root));
  assert.equal(loaded.list()[0].name,"Current");
});

test("only file locations and the active tab persist, scoped to one workspace", () => {
  const local = fixture();
  const recent = local.open();
  const a = project(1), b = project(2);
  recent.remember({...a,source:"secret-source",outputs:[{contents:"secret-output"}]});
  recent.remember(b);
  const tab = {kind:"source",path:"src/main.uc",text:"secret-draft",dirty:true};
  const preview = {kind:"output",path:"out/main.py",contents:"secret-preview"};
  recent.saveTabs(a.root,[tab,preview,{kind:"other",path:"secret-path"}],preview);
  const saved = local.open().list();
  assert.deepEqual(saved[0].open_files,[]);
  assert.deepEqual(saved[1].open_files,[{kind:"source",path:tab.path},{kind:"output",path:preview.path}]);
  assert.deepEqual(saved[1].active_file,saved[1].open_files[1]);
  assert.doesNotMatch(local.persisted(),/secret|dirty/);
  recent.saveTabs(a.root,[tab],preview);
  assert.equal(local.open().list()[1].active_file,null);
});

test("pins survive eviction and clearing, removal stays effective across session saves and startup", () => {
  const local = fixture();
  const recent = local.open();
  for (let n=0;n<26;n++) {
    recent.remember(project(n));
    if (n<5) assert.ok(recent.pin(project(n).root));
  }
  assert.equal(recent.pin(project(25).root),false);
  assert.equal(recent.list().length,20);
  assert.equal(recent.list().filter(row => row.pinned).length,5);
  assert.equal(recent.list()[5].name,"App 25");
  recent.clearUnpinned();
  assert.equal(local.open().list().length,5);
  recent.forget(project(1).root);
  recent.saveTabs(project(1).root,[],null);
  recent.remember(project(1),true);
  assert.equal(local.open().list().length,4);
  recent.remember(project(1));
  assert.equal(local.open().list().length,5);
});

test("bad storage, malformed records and unavailable persistence do not break switching", () => {
  const corrupt = fixture("{").open();
  assert.ok(corrupt.warning);
  corrupt.remember(project(1));
  assert.equal(corrupt.list().length,1);
  const limited = recentProjects(() => { throw Error("storage disabled"); });
  limited.remember(project(2));
  assert.ok(limited.warning);
  assert.equal(limited.list()[0].name,"App 2");
  const rows = fixture(JSON.stringify([null,{}, {root:1,name:2},project(1),project(1)])).open();
  assert.equal(rows.list().length,1);
  rows.saveTabs(project(1).root,Array.from({length:200},(_,i) => ({kind:"source",path:i+".uc"})));
  assert.equal(rows.list()[0].open_files.length,128);
});
