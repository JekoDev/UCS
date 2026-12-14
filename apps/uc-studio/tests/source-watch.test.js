import test from "node:test";
import assert from "node:assert/strict";
import { SourceDocument } from "../src/source-document.js";
import { sourcePoller, unavailableOnClose } from "../src/source-watch.js";

test("close protects missing clean files, obsolete paths and failed batches", async () => {
  const { entry, project } = fixture();
  const others = Array.from({length:16}, (_, i) => new SourceDocument(i + ".uc", ""));
  project.files.push(...others.map(item => item.path));
  const gone = new SourceDocument("gone.uc", "last copy");
  const missing = await unavailableOnClose(project, [entry, gone, ...others, {kind:"output"}], (root, paths) => {
    assert.equal(root, project.root);
    assert.ok(!paths.includes(gone.path));
    if (paths.length === 1) throw Error("offline");
    return paths.map(path => path === entry.path ? null : "ok");
  });
  assert.deepEqual([...missing], [gone, entry, others[15]]);
  assert.equal(gone.text, "last copy");
});

function fixture() {
  const entry = new SourceDocument("main.uc", "original");
  const docs = new Map([[entry.key, entry]]);
  return { entry, docs, project:{root:"demo",files:[entry.path]} };
}

test("external edits are compared to saved bytes and never replace drafts", async () => {
  const { entry, docs, project } = fixture();
  entry.text = "draft";
  entry.dirty = true;
  let revision = "1", disk = "original", reads = 0;
  const notices = [];
  const tick = sourcePoller(() => project, docs, () => [revision], () => { reads++; return disk; },
    changes => notices.push(changes.map(item => item.diskStatus)));
  await tick();
  await tick();
  assert.equal(reads, 1);
  revision = "2";
  disk = "other";
  await tick();
  await tick();
  assert.equal(reads, 2);
  assert.equal(entry.text, "draft");
  assert.equal(entry.savedText, "original");
  revision = null;
  await tick();
  assert.equal(reads, 2);
  revision = "3";
  disk = "original";
  await tick();
  assert.deepEqual(notices, [["changed"], ["unavailable"], [""]]);
  assert.equal(entry.text, "draft");
  assert.equal(entry.dirty, true);
});

test("in-flight reads cannot mark a closed, saved or switched document", async () => {
  for (const action of ["close","save","switch"]) {
    const { entry, docs, project } = fixture();
    let snapshot = project;
    const tick = sourcePoller(() => snapshot, docs, () => ["1"], () => {
      if (action === "close") docs.clear();
      if (action === "save") entry.savedText = "new";
      if (action === "switch") snapshot = {...project};
      return "other";
    }, () => assert.fail(action));
    await tick();
    assert.ok(!entry.diskStatus);
  }
});

test("unreadable sources retry and a new save base is checked again", async () => {
  const { entry, docs, project } = fixture();
  let attempts = 0;
  const tick = sourcePoller(() => project, docs, () => ["same"], () => {
    if (++attempts === 1) throw new Error("locked");
    return "new";
  }, () => {});
  await tick();
  assert.equal(entry.diskStatus, "unavailable");
  await tick();
  assert.equal(entry.diskStatus, "changed");
  entry.savedText = "new";
  await tick();
  assert.equal(entry.diskStatus, "");
  assert.equal(attempts, 3);
});

test("source batches rotate, serialize and exclude generated or foreign files", async () => {
  const { docs, project } = fixture();
  for (let i=0; i<20; i++) {
    const entry = new SourceDocument(i + ".uc", "original");
    docs.set(entry.key, entry);
    project.files.push(entry.path);
  }
  const removed = new SourceDocument("foreign.uc", "missing");
  docs.set(removed.key, removed);
  docs.set("output", {kind:"output", path:"main.py"});
  const batches = [];
  const tick = sourcePoller(() => project, docs, (_, paths) => {
    batches.push(paths);
    return paths.map(() => "v");
  }, () => "original", changed => assert.deepEqual(changed, [removed]));
  await Promise.all([tick(),tick()]);
  assert.equal(batches.length, 1);
  await tick();
  assert.equal(batches[0].length, 16);
  assert.deepEqual(new Set(batches.flat()), new Set(project.files));
  assert.equal(removed.diskStatus, "unavailable");
});
