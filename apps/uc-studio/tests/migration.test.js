import test from "node:test";
import assert from "node:assert/strict";
import {describeFile, overview} from "../src/migration.js";

test("migration summary distinguishes references, candidates and skipped files", () => {
  const report = {
    files:["native","schema-candidate","directory","skipped","native"].map(status => ({status})),
    frameworkHints:["flask","fastapi"],
    matchingFunctions:[[{name:"items",path:"a.py",line:4},{name:"items",path:"b.py",line:9}]],
    diagnostics:[{target:"rust",code:"UC2091",line:1,message:"Empty model"}],
  };
  const summary = overview(report);
  assert.match(summary,/1 schema files · 2 native · 1 skipped/);
  assert.match(summary,/flask, fastapi/);
  assert.match(summary,/a.py:4 items  ≈  b.py:9 items/);
  assert.match(summary,/rust · UC2091 · L1 · Empty model/);
});

test("source details retain route, class, method, fields and skip reasons", () => {
  const file = {path:"api.py",status:"native",language:"Python",imports:["fastapi"],
    symbols:[{name:"Item",kind:"class",line:1,methods:["validate"],fields:["title"]}],
    routeHints:[{decorator:"post",path:"/items",handler:"create",line:10}]};
  const details = describeFile(file);
  for (const text of ["fastapi","class Item · L1","validate","title","post /items → create · L10"]) {
    assert.ok(details.includes(text));
  }
  assert.match(describeFile({path:"logic.py",symbols:[{kind:"function",name:"bad",line:2,conversion:"Python truthiness"}]}),/Native · Python truthiness/);
  assert.match(describeFile({path:"bad.py",status:"skipped",reason:"SyntaxError"}),/skipped · SyntaxError/);
});

test("function details link call lines to the original native definition", () => {
  const details = describeFile({path:"fees.py",symbols:[{name:"charge",kind:"function",line:2,
    conversion:"function-candidate",calls:[{line:3,name:"clamp",path:"limits.py",targetLine:7}]}]});
  assert.ok(details.includes("L3 → clamp · limits.py:7"));
});

test("declared packages retain constraints, group and review status apart from source imports", () => {
  const file = {path:"requirements-dev.txt", status:"native", dependencies:[
    {name:"FastAPI", extras:["standard"], constraint:">=0.110,<1", line:2, group:"requirements", conditional:true},
    {name:"widget", directReference:true, group:"extra/tests"},
  ], unparsedDependencies:2, dependencyNotes:["review multiline requirements"]};
  const summary = overview({files:[file, {status:"native", imports:["flask"]}],
    frameworkHints:[], matchingFunctions:[], diagnostics:[]});
  assert.match(summary, /Dependency declarations  2 · manifests 1 · review 1/);
  const details = describeFile(file);
  assert.ok(details.includes("FastAPI[standard]>=0.110,<1 · requirements · conditional · L2"));
  assert.ok(details.includes("widget · extra/tests · direct reference"));
  assert.ok(details.includes("Review manually · 2 entries"));
  assert.ok(details.includes("Review · review multiline requirements"));
  assert.ok(describeFile({path:"pyproject.toml", dependencies:[], dependencyNotes:["invalid TOML"]})
    .includes("Review · invalid TOML"));
});

test("mixed projects keep npm framework declarations distinct from imported Python modules", () => {
  const web = {path:"web/package.json", language:"npm", status:"native", packageName:"@demo/web",
    declaredFrameworks:["React"], dependencies:[
      {name:"react", group:"runtime", constraint:"^19.0.0"},
      {name:"@demo/shared", group:"development", workspace:true, matchingManifest:"shared/package.json"},
      {name:"alias", group:"peer", specOmitted:true},
    ]};
  const report = {files:[web,{path:"requirements.txt", dependencies:[{name:"fastapi"}]}],
    frameworkHints:["flask"], matchingFunctions:[], diagnostics:[]};
  const summary = overview(report);
  assert.ok(summary.includes("Framework hints  flask"));
  assert.ok(summary.includes("Dependency declarations  4 · manifests 2"));
  assert.ok(summary.includes("npm manifests  1 · declared frameworks  React"));
  const text = describeFile(web);
  for (const part of ["Package  @demo/web","react ^19.0.0 · runtime","development · workspace",
      "Name match → shared/package.json","alias · peer · specification omitted"]) assert.ok(text.includes(part));
});

test("TypeScript structural drafts show mapping limits and field order", () => {
  const file = {path:"models.ts", language:"TypeScript", status:"schema-candidate",
    schemaNote:"UC values are immutable", symbols:[{kind:"interface", name:"Product", line:4, fields:["price","tags"]}]};
  const text = describeFile(file);
  assert.ok(text.includes("interface Product · L4"));
  assert.ok(text.includes("Fields  price, tags"));
  assert.ok(text.includes("immutable"));
  assert.ok(overview({files:[file], frameworkHints:[], matchingFunctions:[], diagnostics:[]})
    .includes("number → finite Float"));
  assert.ok(describeFile({language:"TypeScript", status:"native", reason:"L3 optional properties require manual review"})
    .includes("L3 optional properties"));
});

test("TypeScript type import details point to the source export and preserve local aliases", () => {
  const details = describeFile({path:"ui/card.ts", typeImports:[
    {name:"Label",local:"Title",line:2,path:"models/index.ts",targetLine:7},
    {name:"Price",local:"Price",line:2,path:"models/index.ts",targetLine:9},
  ]});
  assert.ok(details.includes("L2 · Label as Title → models/index.ts:7"));
  assert.ok(details.includes("L2 · Price → models/index.ts:9"));
});

test("typed TypeScript function candidates show their input assumptions and native reasons", () => {
  const file = {path:"logic.ts", language:"TypeScript", status:"function-candidate",
    functionNote:"Use finite numbers.", symbols:[
      {kind:"function", name:"ready", line:2, conversion:"function-candidate"},
      {kind:"function", name:"same", line:3, conversion:"coercion or reference comparison"},
    ]};
  const text = describeFile(file);
  assert.ok(text.includes("Use finite numbers."));
  assert.ok(text.includes("function ready · L2"));
  assert.ok(text.includes("Native · coercion or reference comparison"));
  assert.ok(overview({files:[file], frameworkHints:[], matchingFunctions:[], diagnostics:[], functionCount:1})
    .includes("TypeScript functions"));
});

test("function details retain TypeScript call aliases and renamed private helpers", () => {
  const details = describeFile({path:"ui.ts", symbols:[
    {kind:"function", name:"describe", line:2, calls:[
      {local:"accept", name:"allowed", path:"rules.ts", line:4, targetLine:2}
    ]},
    {kind:"function", name:"positive", line:7, ucName:"ts_abc_positive"},
  ]});
  assert.ok(details.includes("L4 → accept → allowed · rules.ts:2"));
  assert.ok(details.includes("UC name · ts_abc_positive"));
});

test("wire exports report restored types independently of ordinary TS imports", () => {
  const file = {path:"models.d.ts", language:"TypeScript", wireVersion:1, status:"schema-candidate",
    schemaNote:"UC wire models v1"};
  const summary = overview({files:[file], frameworkHints:[], matchingFunctions:[], diagnostics:[]});
  assert.ok(summary.includes("original names and Int fields restored"));
  assert.ok(!summary.includes("number → finite Float"));
});

test("wire imports keep the TypeScript alias and identify the original UC model", () => {
  const text = describeFile({path:"view.ts", language:"TypeScript", status:"function-candidate",
    typeImports:[{line:2, name:"UcModel_ProductPage", local:"Page", path:"models.d.ts", targetLine:5, ucName:"ProductPage"}]});
  assert.ok(text.includes("UcModel_ProductPage as Page → models.d.ts:5 · UC model ProductPage"));
});
