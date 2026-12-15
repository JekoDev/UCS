import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import catalog from "../src/de.js";
import { language, matchesCommand, translate, setLabel } from "../src/i18n.js";

test("language falls back to English and arbitrary content has no dictionary lookup through prototypes", () => {
  for (const value of [undefined, null, "DE", "fr", "constructor"]) assert.equal(language(value),"en");
  assert.equal(language("de"),"de");
  assert.equal(translate("Save","de"),"Speichern");
  assert.equal(translate("Save","en"),"Save");
  for (const raw of ["__proto__", "constructor", "src/Save.uc", "UC0010: example", "<b>Save</b>"])
    assert.equal(translate(raw,"de"),raw);
});

test("German palette accepts English and German searches and ignores case", () => {
  const cmd = { label:"Zoom in interface", category:"Settings" };
  for (const query of ["zoom in", "settings", "OBERFLÄCHE", " einstellungen "])
    assert.equal(matchesCommand(cmd,query,"de"),true);
  assert.equal(matchesCommand(cmd,"Oberfläche","en"),false);
  assert.equal(matchesCommand(cmd,"Generate","de"),false);
});

test("catalog covers the shell, dialog labels, accessibility text and palette commands", () => {
  const main = readFileSync(new URL("../src/main.js",import.meta.url),"utf8").replaceAll("\r\n","\n");
  const shell = main.split("root.innerHTML = `")[1].split("\n`;")[0];
  const commands = main.slice(main.indexOf("function availableCommands"),main.indexOf("function openCommandPalette"));
  const keys = new Set();
  for (const [,text] of shell.matchAll(/>([^<>]+)</g)) {
    const key = text.trim().replaceAll("&amp;","&");
    if (/[A-Za-z]/.test(key) && !key.includes("$") && !key.includes(".join(") &&
        !["English","Deutsch"].includes(key)) keys.add(key);
  }
  for (const [,key] of shell.matchAll(/(?:aria-label|placeholder|title)="([^"]+)"/g)) keys.add(key);
  for (const [,label,category] of commands.matchAll(/label: ([^,]+), category: "([^"]+)"/g)) {
    keys.add(category);
    for (const [,key] of label.matchAll(/"([^"]+)"/g)) keys.add(key);
  }
  assert.ok(keys.size > 350);
  assert.deepEqual([...keys].filter(key => !Object.hasOwn(catalog,key)),[]);
  for (const [source,text] of Object.entries(catalog)) {
    assert.ok(text.trim().length && !text.includes("�"),source);
  }
});

test("label assignments use plain text", () => {
  const node = { dataset:{}, set innerHTML(_) { assert.fail(); } };
  setLabel(node,"<strong>test</strong>");
  assert.equal(node.textContent,"<strong>test</strong>");
});
