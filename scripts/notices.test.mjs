import test from "node:test";
import assert from "node:assert/strict";
import {mkdtempSync, rmSync, writeFileSync} from "node:fs";
import {join} from "node:path";
import {tmpdir} from "node:os";
import {createHash} from "node:crypto";
import {evidence, localPath, render, supplementalEvidence} from "./notices.mjs";

const a = {id:"cargo a 1",license:"MIT",files:[{path:"LICENSE",body:"shared"}]};
const b = {...a,id:"npm b 2"};

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(),"uc-license-"));
  const pkg = {name:"demo", manifest_path:join(dir,"Cargo.toml"), repository:"https://github.com/x/y/", license:"MIT"};
  const rev = "a".repeat(40);
  const text = "sample license\n";
  const digest = createHash("sha256").update(text).digest("hex");
  const record = {rev,repository:"https://github.com/x/y",license:"MIT",files:{LICENSE:digest}};
  const blobs = {[digest]:text};
  writeFileSync(join(dir,".cargo_vcs_info.json"),JSON.stringify({git:{sha1:rev},path_in_vcs:"selectors"}));
  t.after(() => rmSync(dir,{recursive:true}));
  return {dir,pkg,record,blobs,digest};
}

test("upstream references bind the declared license, repository, revision and file bytes", t => {
  const {pkg,record,blobs,digest} = fixture(t);
  const files = supplementalEvidence(pkg,record,blobs);
  assert.deepEqual(files,[{path:record.repository+"/blob/"+record.rev+"/LICENSE",body:"sample license"}]);
  const result = render([{...a,files,supplemental:true}]);
  assert.equal(result.review,0);
  assert.equal(result.supplemental,1);
  for (const change of [{license:"BSD"}, {repository:"https://github.com/a/b"}, {rev:"b".repeat(40)}])
    assert.throws(() => supplementalEvidence(pkg,{...record,...change},blobs),/metadata mismatch/);
  assert.throws(() => supplementalEvidence(pkg,record,{[digest]:"changed"}),/Invalid supplemental/);
  assert.throws(() => supplementalEvidence(pkg,{...record,files:{AUTHORS:digest}},blobs),/Missing supplemental/);
});

test("selectors needs its source notice as well as a copy of the MPL", t => {
  const {dir,pkg,record,blobs,digest} = fixture(t);
  pkg.name = "selectors";
  pkg.license = record.license = "MPL-2.0";
  record.files = {"MPL-2.0.txt":digest};
  writeFileSync(join(dir,"lib.rs"),"// missing");
  assert.throws(() => supplementalEvidence(pkg,record,blobs),/Unexpected selectors/);
  writeFileSync(join(dir,"lib.rs"),"/* This Source Code Form\r\n * notice\r\n * https://mozilla.org/MPL/2.0/. */\r\nfn main() {}");
  const [notice,license] = supplementalEvidence(pkg,record,blobs);
  assert.match(notice.path,/selectors\/lib.rs#L1-L3$/);
  assert.doesNotMatch(notice.body,/main|\r/);
  assert.equal(license.path,"https://www.mozilla.org/media/MPL/2.0/index.txt");
});

test("deduplicate packages and texts, retain references and sort by identity", () => {
  const result = render([b,a,a]);
  assert.deepEqual(result,render([a,b]));
  assert.equal(result.sections,1);
  assert.equal(result.packages,2);
  assert.equal(result.output.match(/LICENSE \[1\]/g).length,2);
  assert.throws(() => render([a,{...a,license:"BSD"}]),/Conflicting/);
});

test("flag absent notices or declarations and reject sensitive text", () => {
  assert.equal(render([{...a,files:[]},{...b,license:null}]).review,2);
  const marker = ["-----BEGIN","PRIVATE","KEY-----"].join(" ");
  assert.throws(() => render([{...a,files:[{path:"LICENSE",body:marker}]}]),/private key/);
});

test("normalize notices and include explicitly declared files only within the package", t => {
  const dir = mkdtempSync(join(tmpdir(),"uc-notices-"));
  t.after(() => rmSync(dir,{recursive:true}));
  for (const name of ["LICENSE-MIT","terms.txt","README"]) writeFileSync(join(dir,name),"test \r\n");
  assert.deepEqual(evidence(dir,"./terms.txt"),[
    {path:"LICENSE-MIT",body:"test"},{path:"terms.txt",body:"test"}
  ]);
  for (const path of ["../secret","/outside","D:/data","..\\outside","LICENSE:stream"])
    assert.throws(() => localPath(dir,path),/Invalid|Unexpected/);
});
