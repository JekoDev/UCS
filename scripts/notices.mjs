// Read installed package data only. Run after npm ci and both locked Cargo builds.
import {execFileSync} from "node:child_process";
import {createHash} from "node:crypto";
import {lstatSync, readFileSync, readdirSync, writeFileSync} from "node:fs";
import {dirname, join, resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {checkText} from "./check-source.mjs";

const root = fileURLToPath(new URL("../", import.meta.url));
const app = join(root, "apps/uc-studio");
const target = "x86_64-pc-windows-msvc";
const compare = (a,b) => a < b ? -1 : a > b ? 1 : 0;

export function localPath(base, relative) {
  if (!relative || /[\x00-\x1f\\:]/.test(relative))
    throw Error("Unexpected package path " + relative);
  for (const part of relative.split("/")) {
    if (!part || part === "." || part === "..") throw Error("Invalid path component");
    base = join(base, part);
    if (lstatSync(base).isSymbolicLink()) throw Error("Unexpected link " + relative);
  }
  return base;
}

export function evidence(dir, explicit) {
  const paths = new Set();
  function collect(prefix) {
    for (const name of readdirSync(prefix ? localPath(dir,prefix) : dir).sort()) {
      if (!prefix && !/^(?:licen[cs]e|copying|notice|copyright|unlicense|authors)/i.test(name)) continue;
      const path = prefix ? prefix + "/" + name : name;
      const stat = lstatSync(localPath(dir,path));
      if (stat.isDirectory()) collect(path);
      else if (stat.isFile()) paths.add(path);
    }
  }
  collect("");
  if (explicit) paths.add(explicit.replaceAll("\\","/").replace(/^\.\//,""));
  return [...paths].sort().map(path => {
    const body = new TextDecoder("utf-8",{fatal:true}).decode(readFileSync(localPath(dir,path)))
      .replace(/\r\n?/g,"\n").replace(/[ \t]+$/gm,"").replace(/\n+$/,"");
    if (!body.trim() || body.includes("\0")) throw Error("Invalid notice " + path);
    return {path, body};
  });
}

// A supplement is specific to the downloaded crate, not just its SPDX label.
// Check the crate's own VCS record as well as Cargo metadata and the saved bytes.
export function supplementalEvidence(pkg, record, blobs) {
  const dir = dirname(pkg.manifest_path);
  const vcs = JSON.parse(readFileSync(localPath(dir,".cargo_vcs_info.json"),"utf8"));
  if (!/^[a-f0-9]{40}$/.test(record.rev) || vcs.git?.sha1 !== record.rev || vcs.git.dirty ||
      pkg.repository?.replace(/\/$/,"") !== record.repository || pkg.license !== record.license ||
      !/^https:\/\/github\.com\/[\w.-]+\/[\w.-]+$/.test(record.repository))
    throw Error("Supplement metadata mismatch for " + pkg.name);
  const files = [];
  const base = record.repository + "/blob/" + record.rev + "/";
  if (pkg.name === "selectors") {
    const header = readFileSync(localPath(dir,"lib.rs"),"utf8").replace(/\r\n/g,"\n").split("\n").slice(0,3).join("\n");
    if (vcs.path_in_vcs !== "selectors" || !header.startsWith("/* This Source Code Form") ||
        !header.endsWith("https://mozilla.org/MPL/2.0/. */") || record.license !== "MPL-2.0")
      throw Error("Unexpected selectors source notice");
    files.push({path:base+"selectors/lib.rs#L1-L3",body:header});
  }
  for (const [name,digest] of Object.entries(record.files)) {
    const body = blobs[digest];
    if (!/^[\w.-]+$/.test(name) || name.startsWith(".") || typeof body !== "string" ||
        !body.trim() || body.includes("\0") || createHash("sha256").update(body).digest("hex") !== digest)
      throw Error("Invalid supplemental text for " + pkg.name + "/" + name);
    const path = pkg.name === "selectors" ? "https://www.mozilla.org/media/MPL/2.0/index.txt" : base+name;
    files.push({path,body:body.replace(/\r\n?/g,"\n").replace(/[ \t]+$/gm,"").replace(/\n+$/,"")});
  }
  if (!Object.keys(record.files).some(name => /^(?:licen[cs]e(?:[-_]|$)|MPL-2\.0\.txt$)/i.test(name)))
    throw Error("Missing supplemental license for " + pkg.name);
  return files;
}

function packages() {
  const result = [];
  const internal = new Set();
  const supplements = JSON.parse(readFileSync(join(root,"scripts/notice-sources.json"),"utf8"));
  const remaining = new Set(Object.keys(supplements.packages));
  for (const cwd of [root, join(app,"src-tauri")]) {
    const data = JSON.parse(execFileSync("cargo",["metadata","--format-version","1",
      "--locked","--offline","--filter-platform",target],{cwd,maxBuffer:32*1024*1024}));
    for (const id of data.workspace_members) internal.add(id);
    for (const p of data.packages) {
      if (internal.has(p.id)) continue;
      if (p.source !== "registry+https://github.com/rust-lang/crates.io-index")
        throw Error("Review non-registry package " + p.name);
      const key = p.name + " " + p.version;
      const record = supplements.packages[key];
      const files = evidence(dirname(p.manifest_path),p.license_file);
      if (record) {
        files.push(...supplementalEvidence(p,record,supplements.blobs));
        remaining.delete(key);
      }
      result.push({id:"cargo " + key, license:p.license, files, supplemental:Boolean(record)});
    }
  }
  if (remaining.size) throw Error("Review obsolete notice records: " + [...remaining].join(", "));
  const lock = JSON.parse(readFileSync(join(app,"package-lock.json"),"utf8"));
  for (const [path,p] of Object.entries(lock.packages)) {
    if (!path || p.dev) continue;
    if (!path.startsWith("node_modules/") || p.link) throw Error("Review " + path);
    const dir = localPath(app,path);
    const installed = JSON.parse(readFileSync(localPath(dir,"package.json"),"utf8"));
    const name = path.split("node_modules/").at(-1);
    if (installed.name !== name || installed.version !== p.version)
      throw Error("Run npm ci to restore " + path);
    result.push({id:"npm " + name + " " + p.version, license:p.license ?? installed.license,
      files:evidence(dir)});
  }
  return result;
}

export function render(entries) {
  const rows = new Map(), texts = new Map(), missing = [];
  for (const entry of entries.sort((a,b) => compare(a.id,b.id))) {
    const {id,license,files} = entry;
    if (rows.has(id) && rows.get(id) !== JSON.stringify(entry)) throw Error("Conflicting " + id);
    rows.set(id,JSON.stringify(entry));
    if (!license || !files.some(f => !/^authors/i.test(f.path))) missing.push(id);
    for (const {body} of files) {
      if (!texts.has(body)) texts.set(body,texts.size+1);
    }
  }
  const gaps = [...new Set(missing)];
  const supplemental = [...new Set(entries.filter(e => e.supplemental).map(e => e.id))];
  const lines = ["UC / UC Studio third-party notices (review draft)", "",
    "UC / UC Studio first-party code", readFileSync(join(root,"LICENSE"),"utf8").replace(/\r\n/g,"\n").trimEnd(), "",
    "Third-party components retain their own licenses.", "",
    "Windows x64. Includes both Cargo metadata graphs (including build and test dependencies)",
    "and npm dependencies outside the dev-only graph. This is a conservative inventory.",
    "Review nested assets, generated templates, toolchains and the WebView2 installer separately.",
    "Generated by scripts/notices.mjs. File references below point to shared text sections.",
    "", "Packages with missing metadata or no notice evidence ("+gaps.length+")",
    ...gaps, "", "Supplemental evidence for packages without root notices ("+supplemental.length+")",
    "Review these upstream references and embedded texts before distribution.",
    ...supplemental, "", "Package inventory (" + rows.size + ")"];
  for (const row of rows.values()) {
    const {id,license,files} = JSON.parse(row);
    lines.push("",id+" | "+(license || "unknown"));
    for (const {path,body} of files) lines.push("  "+path+" ["+texts.get(body)+"]");
  }
  for (const [body,n] of texts) lines.push("","========== ["+n+"] ==========",body);
  const output = lines.join("\n")+"\n";
  const issue = checkText(output);
  if (issue) throw Error(issue);
  return {output,packages:rows.size,sections:texts.size,review:gaps.length,supplemental:supplemental.length};
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const file = join(root,"THIRD_PARTY_NOTICES.txt");
  const {output,...summary} = render(packages());
  if (process.argv[2] === "--write") writeFileSync(file,output);
  else if (readFileSync(file,"utf8") !== output) throw Error("Stale third-party notices");
  else if (summary.review) throw Error("Missing third-party notice evidence");
  console.log(summary);
}
