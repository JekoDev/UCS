import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { execFile, execFileSync } from "node:child_process";
import { promisify } from "node:util";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmdirSync, statSync, unlinkSync, utimesSync, writeFileSync } from "node:fs";
import { basename, dirname, isAbsolute, join, resolve } from "node:path";
import assert from "node:assert/strict";
import { run } from "@tauri-apps/cli";

if (process.platform !== "win32") throw new Error("Requires Windows and WebView2");
mkdirSync("target", { recursive: true });
const root = mkdtempSync(resolve(process.env.UC_PREVIEW_CATALOG === "1" ? tmpdir() : "target", "preview-test-"));
console.log("Preview fixture", root);
mkdirSync(join(root, "src"));
writeFileSync(join(root, "uc.project"), "UC-PROJECT 3\ntarget=python\nsourceRoot=src\noutput=build/main.py\nsplit=single\n");
writeFileSync(join(root, "src/main.uc"), 'fn main() {\n    print("Hello from UC");\n}\n');
process.env.UC_PREVIEW_FIXTURE = root;
const tools = mkdtempSync(resolve("target", "preview-tools-"));
const requests = [];
const modelServer = createServer((request,response) => {
  let body = "";
  request.setEncoding("utf8");
  request.on("data", chunk => { body += chunk; });
  request.on("end", () => {
    requests.push({ path:request.url, body });
    response.writeHead(200,{"Content-Type":"application/json"});
    response.end(JSON.stringify({message:{content:requests.length === 1 ? "<b>test reply</b>" : JSON.stringify({replacement:"Goodbye"})},prompt_eval_count:8,eval_count:3}));
  });
});
const checker = join(tools, "python.exe");
try {
  execFileSync("rustc", ["--edition=2021", "benchmarks/slow-checker.rs", "-o", checker], {windowsHide:true});
  if (process.env.UC_PREVIEW_CATALOG === "1") {
    await new Promise((resolve,reject) => modelServer.once("error",reject).listen(0,"127.0.0.1",resolve));
    process.env.UC_PREVIEW_MODEL_PORT = String(modelServer.address().port);
  }
  await runPreview();
} finally {
  if (modelServer.listening) modelServer.close();
  if (existsSync(checker)) unlinkSync(checker);
  if (existsSync(join(tools, "python.pdb"))) unlinkSync(join(tools, "python.pdb"));
  rmdirSync(tools);
}

async function runPreview() {
  process.env.UC_PREVIEW_CHECKER = checker;
  writeFileSync(join(root, "src/z.uc"), "// original\n");
  writeFileSync(join(root, "src/zz.uc"), "// moved\n");
  const longSource = "export fn section() {\n" + "    // folded\n".repeat(80) + "}\n" +
    Array.from({length:1200}, (_, i) => "// row " + i + "\n").join("");
  writeFileSync(join(root, "src/scroll.uc"), longSource);
  if (process.env.UC_PREVIEW_CATALOG === "1") {
    writeFileSync(join(root, "src/usage.uc"), 'import "src/scroll.uc";\nfn caller() { section(); }\n');
  }
  process.env.CARGO_TARGET_DIR = resolve("target", "preview-native");
  await run(["build", "--no-bundle", "--config", "benchmarks/preview.conf.json"]);
  const config = join(process.env.APPDATA, "com.leafypaw.ucstudio.previewtest");
  let fixtureSnapshot;
  const catalogs = ["flask-catalog", "fastapi-catalog"];
  const schema = "from dataclasses import dataclass\n@dataclass(frozen=True)\nclass Item:\n    tags: list[str]\n";
  if (process.env.UC_TEST_PYTHON) catalogs.push("migration");
  for (const stage of process.env.UC_PREVIEW_CATALOG === "1" ? catalogs : ["save", "discard", "interrupt", "recover", "retain", "discardHeld", "clean", "busy", "blockedCleanup",
    "versionExit", "validationExit", "baseline", "reverse", "reverseUndo", "finish", "watch", "sourceWatch", "missingSource",
    "moveDraft", "moveRestart", "testsPanel", "testHistory", "flask", "fastapi", ...catalogs]) {
    if (stage === "migration") {
      mkdirSync(join(root, "existing"));
      writeFileSync(join(root,"existing/models.py"),schema);
      mkdirSync(join(root,"existing/web"));
      writeFileSync(join(root,"existing/web/models.d.ts"), readFileSync(join(root,"flask-catalog/models.d.ts")));
      writeFileSync(join(root,"existing/web/page.ts"), "import type { UcModel_ProductPage as Page } from './models';\nexport function cursorText(page: Page): string { return 'after=' + page.cursor; }\nexport function firstKey(page: Page): string { if (page.keys.length === 0) return 'empty'; return page.keys[0]; }\nexport function unsafeKey(page: Page): string { return page.keys[0]; }\nexport function lastKey(page: Page): string { return page.keys.length > 0 ? page.keys[page.keys.length - 1] : 'empty'; }\nexport function keyAt(page: Page, i: number): string { if (!Number.isInteger(i) || i < 0 || i >= page.keys.length) return 'missing'; return page.keys[i]; }");
      writeFileSync(join(root,"existing/web/score.ts"), "export function visible(value: number): boolean { return value >= 0; }");
      writeFileSync(join(root,"existing/web/display.ts"), "import type { Card } from './card';\nimport { visible as show } from './score';\nexport function caption(item: Card): string { return show(item.title.score) ? item.title.caption : 'hidden'; }");
      writeFileSync(join(root,"existing/web/card.ts"), "import type { Label as Title } from './types';\nexport interface Card { title: Title }");
      writeFileSync(join(root,"existing/web/types.ts"), "export interface Label { readonly caption: string; score: number }");
      writeFileSync(join(root,"existing/web/package.json"), JSON.stringify({dependencies:{react:"^19.0.0"}}));
      writeFileSync(join(root,"existing/requirements.txt"),"fastapi>=0.100\n-r other.txt\n");
      writeFileSync(join(root,"existing/api.py"),"import fastapi\nfrom rules import positive as valid\n@app.get('/items')\ndef items(): return []\ndef ready(count: int) -> bool:\n    return valid(count)\n");
      writeFileSync(join(root,"existing/rules.py"),"def positive(count: int) -> bool:\n    return count > 0\n");
    }
    if (stage === "reverse") {
      const native = join(root, "build/main.py");
      writeFileSync(native, readFileSync(native, "utf8").replace("xD queued", "xD imported"));
      const main = join(root, "src/main.uc");
      writeFileSync(main, "// local 🌿\n" + readFileSync(main, "utf8"));
    }
    const checking = stage === "versionExit" || stage === "validationExit";
    const env = {...process.env};
    if (checking) {
      const key = Object.keys(env).find(key => key.toLowerCase() === "path");
      env[key] = tools + ";" + env[key];
    }
    // Only create an empty obstacle at this run's previously cleared snapshot.
    // Exclusive creation fails if any draft still exists.
    if (stage === "blockedCleanup") mkdirSync(fixtureSnapshot);
    try {
      const exe = join(process.env.CARGO_TARGET_DIR, "release/uc-studio.exe");
      const options = {windowsHide:true, timeout:60000, env};
      if (stage === "missingSource" || stage === "moveDraft") {
        const name = stage === "missingSource" ? "main" : "z";
        const path = join(root, "src", name + ".uc");
        const moved = join(root, "moved-" + name + ".uc");
        const previous = readFileSync(path, "utf8");
        const timer = setInterval(() => {
          if (!existsSync(moved) && readFileSync(join(config, "logs/uc-studio.jsonl"), "utf8")
              .includes(basename(root) + " READY move-" + name)) renameSync(path, moved);
        }, 100);
        try { await promisify(execFile)(exe, [], options); }
        finally { clearInterval(timer); }
        assert.equal(existsSync(path), false);
        assert.equal(readFileSync(moved, "utf8"), previous);
        if (stage === "missingSource") renameSync(moved, path);
      } else if (stage === "sourceWatch") {
        const path = join(root, "src/main.uc");
        const previous = readFileSync(path, "utf8");
        const clean = previous.replace("xD imported", "xD reloaded");
        const conflict = clean.replace("xD reloaded", "xD external");
        let step = 0;
        const timer = setInterval(() => {
          const log = readFileSync(join(config, "logs/uc-studio.jsonl"), "utf8");
          if (!step && log.includes(basename(root) + " READY source-clean")) {
            writeFileSync(path, clean);
            step++;
          } else if (step === 1 && log.includes(basename(root) + " READY source-draft")) {
            writeFileSync(path, conflict);
            step++;
          }
        }, 100);
        try { await promisify(execFile)(exe, [], options); }
        finally { clearInterval(timer); }
        assert.equal(step, 2);
        assert.equal(readFileSync(path, "utf8"), conflict);
      } else if (stage === "watch") {
        const path = join(root, "build/main.py");
        const original = readFileSync(path, "utf8");
        const changed = original.replace("xD imported", "xD external");
        assert.notEqual(changed, original);
        const seconds = Math.floor(statSync(path).mtimeMs / 1000);
        utimesSync(path, seconds, seconds);
        const baseline = statSync(path, {bigint:true});
        function writePreservingTime(text) {
          writeFileSync(path, text);
          utimesSync(path, seconds, seconds);
          const current = statSync(path, {bigint:true});
          assert.equal(current.size, baseline.size);
          assert.equal(current.mtimeNs, baseline.mtimeNs);
          assert.equal(current.birthtimeNs, baseline.birthtimeNs);
        }
        let step = 0;
        const timer = setInterval(() => {
          const log = readFileSync(join(config, "logs/uc-studio.jsonl"), "utf8");
          if (!step && log.includes(basename(root) + " READY watch-start")) {
            writePreservingTime(changed);
            step++;
          } else if (step === 1 && log.includes(basename(root) + " READY watch-conflict")) {
            assert.equal(readFileSync(path, "utf8"), changed);
            writePreservingTime(original);
            step++;
          }
        }, 100);
        try { await promisify(execFile)(exe, [], options); }
        finally { clearInterval(timer); }
        assert.equal(step, 2, "Expected both equal-size edits with preserved timestamps");
      } else if (stage === "flask-catalog" && modelServer.listening) {
        await promisify(execFile)(exe, [], options);
      } else execFileSync(exe, [], {...options, stdio:"ignore"});
    } finally {
      if (stage === "blockedCleanup") rmdirSync(fixtureSnapshot);
    }
    const log = readFileSync(join(config, "logs/uc-studio.jsonl"), "utf8");
    const messages = log.trim().split("\n").filter(line => line.includes(basename(root)))
      .map(line => JSON.parse(line).message);
    assert.equal(messages.at(-1), basename(root) + " READY " + stage);
    if (stage === "flask-catalog" && process.env.UC_PREVIEW_CATALOG === "1") {
      assert.equal(requests.length,4);
      const context = JSON.parse(requests[3].body).messages;
      assert.equal(context.length,1);
      assert.match(context[0].content,/draftOnly/);
      assert.doesNotMatch(context[0].content,/Hello from UC|hidden body|hello-uc/);
      const attached = JSON.parse(requests[2].body).messages;
      assert.equal(attached.length,1);
      assert.match(attached[0].content,/Hello from UC/);
      assert.doesNotMatch(requests[2].body,/unsaved fixture/);
      const edit = JSON.parse(requests[1].body);
      assert.equal(edit.messages.length,1);
      assert.match(edit.messages[0].content,/replacement/);
      assert.ok(edit.messages[0].content.endsWith("UC:\nHello"));
      assert.equal(requests[0].path,"/api/chat");
      assert.deepEqual(JSON.parse(requests[0].body),{model:"fixture",stream:false,messages:[{role:"user",content:"Question\n\nUC:\nHello"}]});
      console.log("Verified four approved requests, project scope, disk and unsaved editor isolation, plain text reply, edit comparison, cancellation, apply and undo over loopback");
      const sample = join(root,"hello-uc");
      assert.match(readFileSync(join(sample,"uc.project"),"utf8"), /^target=javascript\r?$/m);
      assert.equal(existsSync(join(sample,".git")),false);
      console.log("Verified first-run setup, PATH inventory, reviewed JavaScript example and direct UC execution with drafts, stop and test error navigation plus direct UC debugging, conditional stops, watches and stepping");
    }
    if (stage === "testHistory") {
      const marker = messages.find(message => message.includes(" READY debug-pid "));
      assert.match(marker ?? "", / READY debug-pid [1-9]\d*$/);
      const pid = Number(marker.split(" READY debug-pid ")[1]);
      assert.throws(() => process.kill(pid, 0), {code:"ESRCH"}, "Python debugger survived Ctrl+Q");
      console.log("Verified debugger process exit after Ctrl+Q");
    }
    if (checking) {
      const marker = join(root, stage + ".uc");
      const [pidLine, pathLine] = readFileSync(marker, "utf8").split("\n");
      assert.match(pidLine, /^\/\/ [1-9]\d*$/);
      const pid = Number(pidLine.slice(3));
      assert.throws(() => process.kill(pid, 0), {code:"ESRCH"}, "Checker still running after exit");
      const elapsed = Date.now() - statSync(marker).mtimeMs;
      assert.ok(elapsed >= 0 && elapsed < 4500, "Unexpected checker exit timing: " + elapsed);
      if (stage === "validationExit") {
        const file = pathLine.slice(3);
        assert.ok(isAbsolute(file));
        assert.match(basename(dirname(file)), /^uc-validation-\d+-\d+$/);
        assert.equal(existsSync(dirname(file)), false, "Validation scratch directory survived exit");
      }
      console.log("Verified checker exit in", Math.round(elapsed), "ms", stage);
    }
    if (stage === "save") {
      const rounds = messages.find(message => message.includes(" READY rounds-ms "));
      assert.ok(rounds, "Missing Generate and Alt+F12 samples");
      const samples = JSON.parse(rounds.split(" READY rounds-ms ")[1]);
      for (const key of ["split","generate","full"]) {
        assert.equal(samples[key].length,12);
        assert.ok(samples[key].every(n => Number.isInteger(n) && n >= 0));
      }
      console.log(rounds);
      const timing = messages.find(message => message.includes(" READY split-ms "));
      assert.ok(timing, "Missing split preview latency samples");
      const sample = JSON.parse(timing.split(" READY split-ms ")[1]);
      assert.equal(sample.times.length, 11);
      assert.equal(sample.rendered, sample.times.length, "Python preview DOM missed an edit");
      console.log(timing);
      const burst = messages.find(message => message.includes(" READY burst-frames "));
      assert.ok(burst, "Missing continuous typing sample");
      console.log(burst);
      const scroll = messages.find(message => message.includes(" READY scroll-px "));
      assert.ok(scroll, "Missing scroll restoration check");
      console.log(scroll);
    }
    const state = JSON.parse(readFileSync(join(config, "state.json"), "utf8"));
    if (stage === "migration") {
      assert.equal(basename(state.last_workspace),"imported-project");
      assert.deepEqual(readdirSync(join(root,"existing")).sort(),["api.py","models.py","requirements.txt","rules.py","web"]);
      assert.deepEqual(JSON.parse(readFileSync(join(root,"existing/web/package.json"),"utf8")), {dependencies:{react:"^19.0.0"}});
      assert.equal(readFileSync(join(root,"existing/requirements.txt"),"utf8"),"fastapi>=0.100\n-r other.txt\n");
      assert.equal(readFileSync(join(root,"existing/models.py"),"utf8"),schema);
      assert.equal(readFileSync(join(root,"existing/web/types.ts"),"utf8"),"export interface Label { readonly caption: string; score: number }");
      assert.equal(readFileSync(join(root,"existing/web/card.ts"),"utf8"),"import type { Label as Title } from './types';\nexport interface Card { title: Title }");
      assert.match(readFileSync(join(root,"imported-project/src/imported.uc"),"utf8"),/model Card [^}]*title: Label/);
      assert.match(readFileSync(join(root,"imported-project/src/imported.uc"),"utf8"),/model Label [^}]*score: Float/);
      assert.match(readFileSync(join(root,"imported-project/src/imported.uc"),"utf8"),/model ProductPage [^}]*keys: Array<Int>/);
      const draft = readFileSync(join(root,"imported-project/src/imported.uc"),"utf8");
      assert.match(draft, /ucWireDecimal\(page.keys\[0\]\)/);
      assert.doesNotMatch(draft, /fn unsafeKey/);
      assert.ok(draft.includes("ucWireDecimal(page.keys[ucArrayIndex(i)])"));
      assert.ok(draft.includes("ucWireDecimal(page.keys[length(page.keys) - 1])"));
      assert.match(readFileSync(join(root,"imported-project/src/imported.uc"),"utf8"),/ucWireDecimal\(page.cursor\)/);
      assert.match(readFileSync(join(root,"imported-project/src/imported.uc"),"utf8"),/tags: Array<String>/);
      assert.match(readFileSync(join(root,"imported-project/src/imported.uc"),"utf8"),/visible\(item\.title\.score\)/);
      assert.match(readFileSync(join(root,"imported-project/src/imported.uc"),"utf8"),/export fn ready/);
      assert.match(readFileSync(join(root,"imported-project/src/imported.uc"),"utf8"),/export fn caption\(item: Card\) -> String/);
      assert.ok(existsSync(join(root,"imported-project/build/main.py")));
      console.log("Verified migration preview, destination protection, schema creation and generation");
      continue;
    }
    if (catalogs.includes(stage)) {
      const project = join(root, stage);
      const initialized = stage === "flask-catalog" && process.env.UC_PREVIEW_CATALOG === "1";
      assert.equal(existsSync(join(project, ".git", "HEAD")), initialized);
      if (initialized) {
        for (const command of ["ls-files", "remote"]) {
          assert.equal(execFileSync("git", [command], { cwd: project, encoding: "utf8" }), "");
        }
      }
      assert.equal(basename(state.last_workspace), stage);
      assert.deepEqual(state.dirty_sources, []);
      assert.ok(readFileSync(join(project, "uc.project"), "utf8").includes("framework=" + stage.split("-")[0] + "\n"));
      assert.match(readFileSync(join(project, "uc_routes.py"), "utf8"), /\/api\/products/);
      assert.ok(existsSync(join(project, "CATALOG.md")));
      assert.match(readFileSync(join(project, "models.d.ts"), "utf8"), /export interface UcModel_ProductPage/);
      assert.ok(!existsSync(join(project, "demo.db")));
      console.log("Verified project wizard, generation and clean exit for", stage);
      continue;
    }
    if (stage === "flask" || stage === "fastapi") {
      const child = stage + "-api";
      assert.equal(basename(state.last_workspace), child);
      assert.deepEqual(state.dirty_sources, []);
      const destination = stage === "flask" ? "fastapi" : "flask";
      assert.ok(readFileSync(join(root, child, "uc.project"), "utf8").startsWith("UC-PROJECT 6\nframework=" + destination + "\n"));
      assert.match(readFileSync(join(root, child, "uc_routes.py"), "utf8"), /Welcome, /);
      assert.ok(readFileSync(join(root, child, "uc_routes.py"), "utf8").includes("/api/health"));
      const sql = readFileSync(join(root, child, "schema.sql"), "utf8");
      assert.ok(sql.includes('CREATE TABLE "uc_model_Visitor"') && sql.includes('CREATE TABLE "uc_array_7_Visitor_tags"'));
      assert.ok(sql.endsWith("COMMIT;\n"));
      const adapter = readFileSync(join(root, child, "uc_db.py"), "utf8");
      assert.ok(adapter.includes('"Visitor"') && adapter.includes("def page(db, model,"));
      console.log("Verified reviewed SQLite schema and adapter exports for", stage);
      const oldClient = readFileSync(join(root, child, "client.ts"), "utf8");
      const spec = JSON.parse(readFileSync(join(root, child, "openapi.json"), "utf8"));
      assert.equal(spec.openapi, "3.1.0");
      assert.ok(spec.paths["/api/status"].get && !spec.paths["/api/health"]);
      assert.equal(spec.paths["/api/greeting"].get.parameters[0].name, "name");
      const newClient = readFileSync(join(root, child, "client.next.ts"), "utf8");
      assert.ok(oldClient.includes("/api/status") && !oldClient.includes("/api/health"));
      assert.ok(newClient.includes("/api/health") && !newClient.includes("/api/status"));
      assert.deepEqual(newClient.split("\n").sort(), oldClient.replaceAll("/api/status", "/api/health").split("\n").sort());
      console.log("Verified reviewed TypeScript export, comparison and preservation for", stage);
      assert.ok(readFileSync(join(root, child, "app.py"), "utf8").includes("from " + destination + " import"));
      console.log("Verified wizard, draft validation, generation, reviewed switch and exit for", stage, "to", destination);
      continue;
    }
    assert.equal(basename(state.last_workspace), basename(root));
    assert.deepEqual(state.dirty_sources, []);
    assert.equal(readFileSync(join(root, "src/scroll.uc"), "utf8"), longSource);
    const movedZ = ["moveDraft", "moveRestart", "testsPanel", "testHistory"].includes(stage);
    if (movedZ) assert.equal(existsSync(join(root, "src/z.uc")), false);
    assert.equal(readFileSync(join(root, movedZ ? "moved-z.uc" : "src/z.uc"), "utf8"), "// studio\n");
    if (stage === "interrupt") {
      const dir = join(config, "recovery-snapshots");
      const matching = readdirSync(dir, {withFileTypes:true})
        .filter(entry => entry.isFile() && /^[a-f0-9]{16}\.json$/.test(entry.name))
        .map(entry => join(dir, entry.name))
        .filter(path => JSON.parse(readFileSync(path, "utf8")).workspaceRoot === state.last_workspace);
      assert.equal(matching.length, 1, "Expected one snapshot for the fixture");
      fixtureSnapshot = matching[0];
      renameSync(join(root, "src/zz.uc"), join(root, "outside-source-root.uc"));
    }
    if (existsSync(join(root, "outside-source-root.uc"))) {
      assert.equal(existsSync(join(root, "src/zz.uc")), false);
      assert.equal(readFileSync(join(root, "outside-source-root.uc"), "utf8"), "// moved\n");
    }
    const source = readFileSync(join(root, "src/main.uc"), "utf8");
    const python = readFileSync(join(root, "build/main.py"), "utf8");
    if (stage === "sourceWatch" || stage === "missingSource" || movedZ) {
      assert.match(source, /print\("Hello from UC xD external"\)/);
      assert.match(python, /_uc_print\("Hello from UC xD imported"\)/);
    } else if (["reverse", "reverseUndo", "finish", "watch"].includes(stage)) {
      if (stage === "watch") assert.ok(!source.includes("draft under review"));
      assert.match(source, /^\/\/ local 🌿\n/);
      assert.match(source, stage === "reverseUndo" ? /print\("Hello from UC xD queued"\)/ : /print\("Hello from UC xD imported"\)/);
      assert.match(python, /_uc_print\("Hello from UC xD imported"\)/);
    } else if (stage === "busy" || stage === "blockedCleanup" || checking || stage === "baseline") {
      if (stage === "baseline") assert.equal(readdirSync(root).filter(name => name.endsWith(".ucbaseline")).length, 1);
      assert.match(source, /print\("Hello from UC xD queued"\)/);
      assert.match(python, /_uc_print\("Hello from UC xD queued"\)/);
    } else {
      assert.match(source, /print\("Hello from UC xD saved"\)/);
      assert.match(python, /_uc_print\("Hello from UC xD"\)/);
    }
    console.log("Verified native exit, session, source and Python after", stage);
  }
}
