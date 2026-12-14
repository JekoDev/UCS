import {readFileSync} from "node:fs";
import test from "node:test";
import assert from "node:assert/strict";
import {checkPath,checkText,checkContents,checkVersions} from "./check-source.mjs";
import {fileURLToPath} from "node:url";

test("source check rejects machine state and generated payloads", () => {
  for (const path of ["apps/uc-studio/target/app.exe","a/.env.local","hello.ucundo",".uc-reverse-abc.ucbaseline",
    "apps/uc-studio/src/uc-parser.terms.js","backup.PFX","../outside","a/.uc-agent-audit.jsonl"]) {
    assert.ok(checkPath(path),path);
  }
  for (const path of ["Cargo.lock","examples/hello.uc",".github/workflows/ci.yml"]) assert.equal(checkPath(path),undefined);
});

test("text checks recognize private material without printing it", () => {
  assert.ok(checkText(["C:", "Users", "fixture", "work"].join("\\")));
  assert.ok(checkText(["https://","example:example","@example.invalid"].join("")));
  assert.ok(checkText(["-----BEGIN","PRIVATE KEY-----"].join(" ")));
  assert.equal(checkText("https://example.invalid/docs"),undefined);
});

test("credential findings omit the matched value", () => {
  const value = "x".repeat(48);
  for (const prefix of ["ghp_", "github_pat_", "npm_", "sk-proj-", 'client_secret = "', '"apiKey":"']) {
    const finding = checkText(prefix + value + '"');
    assert.ok(finding && !finding.includes(value));
  }
  assert.equal(checkText("const apiKey = process.env.API_KEY"), undefined);
});

test("source inventory rejects binary text, disguised files and credentials in icon metadata", () => {
  const path = "apps/uc-studio/src-tauri/icons/sample.png";
  assert.ok(checkContents("example.md", Buffer.from([255])));
  assert.ok(checkContents("example.md", Buffer.from("data\0")));
  assert.ok(checkContents(path, Buffer.from("wrong signature")));
  const header = Buffer.from("89504e470d0a1a0a","hex");
  assert.ok(checkContents("other.png", header));
  assert.ok(checkContents(path, Buffer.concat([header, Buffer.from("npm_" + "X".repeat(40))])));
  assert.equal(checkContents("example.uc", Buffer.from("🌿")), undefined);
});

test("site media must match the reviewed files and both pages reference real assets", () => {
  const root = new URL("../apps/landing/site/", import.meta.url);
  for (const page of ["index.html", "de.html"]) {
    const html = readFileSync(new URL(page, root), "utf8");
    assert.ok(html.includes('href="https://github.com/JekoDev/UCS"'));
    assert.ok(html.includes('rel="canonical" href="https://www.leafy-paw.com/ucs/'));
    assert.equal(html.split('href="https://buymeacoffee.com/leafypaw"').length, 2);
    assert.doesNotMatch(html, /Coming soon|Bald verfügbar/);
    assert.ok(html.includes('href="https://github.com/JekoDev/UCS/archive/refs/heads/main.zip"'));
    assert.ok(html.includes('href="https://github.com/JekoDev/UCS/blob/main/apps/uc-studio/README.md#development"'));
    assert.doesNotMatch(html, /private alpha|privates repository|releases\/download|sign in with a github account/i);
    for (const [,file] of html.matchAll(/(?:href|src|poster)="([^"#:/]+)"/g)) {
      const bytes = readFileSync(new URL(file, root));
      assert.equal(checkContents("apps/landing/site/" + file, bytes), undefined, file);
    }
  }
  assert.ok(checkContents("apps/landing/site/live.mp4", Buffer.from("modified")));
  assert.ok(checkContents("apps/landing/site/other.png", Buffer.from("unlisted")));
});

test("workspace and studio versions agree", () => {
  assert.ok(checkVersions(fileURLToPath(new URL("../",import.meta.url))));
});
