// Read-only checks of the local source candidate. No index updates or uploads.
import {createHash} from "node:crypto";
import {execFileSync} from "node:child_process";
import {lstatSync, readFileSync} from "node:fs";
import {fileURLToPath} from "node:url";
import {join, resolve} from "node:path";

export function checkPath(path) {
  if (/[\x00-\x1f\\:]|^\/|(?:^|\/)\.{1,2}(?:\/|$)/.test(path)) return "invalid source path";
  if (/(^|\/)(?:target|node_modules|dist|\.git|\.uc-history|\.uc-recovery)(\/|$)/i.test(path) ||
      /(\.exe|\.dll|\.pdb|\.msi|\.zip|\.log|\.ucmanifest|\.ucundo|\.ucbaseline|\.uc-agent-audit\.jsonl)$/i.test(path))
    return "local build or workspace data";
  if (/(^|\/)(?:\.env(?:\..*)?|\.npmrc|id_rsa|id_ed25519)$|\.(?:pem|pfx|p12|key)$/i.test(path))
    return "private configuration or key material";
  if (/^apps\/uc-studio\/src\/uc-parser(?:\.terms)?\.js$/.test(path)) return "generated grammar output";
}

export function checkText(text) {
  if (text.includes("\0")) return "unexpected binary data";
  if (/\b(?:gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{40,}|npm_[A-Za-z0-9]{36,}|sk-(?:proj-|svcacct-)?[A-Za-z0-9_-]{32,})\b/.test(text))
    return "possible access token";
  if (/\b(?:api[_-]?key|access[_-]?token|client[_-]?secret|password)["']?\s*[:=]\s*["'][A-Za-z0-9+_.~/-]{16,}={0,2}["']/i.test(text))
    return "possible hardcoded credential";
  if (/(?:[A-Z]:[\\/]+Users[\\/]+|\/(?:Users|home)\/)[^\\/\s]+[\\/]/i.test(text))
    return "absolute home directory";
  if (/-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----/.test(text)) return "private key block";
  if (/https?:\/\/[^/\s:@"']+:[^/\s@"']+@/i.test(text)) return "URL with embedded credentials";
}

const media = JSON.parse(readFileSync(new URL("../apps/landing/media.json", import.meta.url), "utf8"));

export function checkContents(path, bytes) {
  const match = /^apps\/landing\/site\/([a-z-]+\.(?:png|mp4))$/.exec(path);
  if (match) {
    const digest = createHash("sha256").update(bytes).digest("hex");
    if (digest !== media[match[1]]) return "unreviewed site media";
    return checkText(bytes.toString("latin1").replaceAll("\0", "\n"));
  }
  const extension = path.split(".").pop().toLowerCase();
  const magic = new Map([["png","89504e470d0a1a0a"], ["ico","00000100"], ["icns","69636e73"]]).get(extension);
  if (magic) {
    if (!path.startsWith("apps/uc-studio/src-tauri/icons/") ||
        bytes.subarray(0, magic.length / 2).toString("hex") !== magic) return "unexpected icon file";
    // Scan readable metadata too, without treating binary NULs as text errors.
    return checkText(bytes.toString("latin1").replaceAll("\0", "\n"));
  }
  try {
    return checkText(new TextDecoder("utf-8", {fatal:true}).decode(bytes));
  } catch {
    return "expected UTF-8 source";
  }
}

export function checkVersions(root) {
  const read = path => readFileSync(join(root,path),"utf8");
  const app = "apps/uc-studio/";
  const pkg = JSON.parse(read(app+"package.json"));
  const lock = JSON.parse(read(app+"package-lock.json"));
  const version = JSON.parse(read(app+"src-tauri/tauri.conf.json")).version;
  const cargo = path => read(path).match(/^version\s*=\s*"([^"]+)"\s*$/m)?.[1];
  const versions = [pkg.version, lock.version, lock.packages[""].version,
    cargo("Cargo.toml"), cargo(app+"src-tauri/Cargo.toml")];
  if (!/^\d+\.\d+\.\d+$/.test(version) || versions.some(value => value !== version))
    throw new Error("Version mismatch between workspace, Studio, Tauri or npm lockfile");
  return version;
}

export function checkSource(root) {
  const paths = execFileSync("git", ["ls-files","--cached","--others","--exclude-standard","-z"],
    {cwd:root,encoding:"utf8"}).split("\0").filter(Boolean);
  if (!paths.length) throw new Error("No source files found");
  const failures = [];
  const seen = new Set();
  for (const path of paths) {
    const key = path.toLowerCase();
    let issue = checkPath(path);
    if (seen.has(key)) issue = "duplicate case-insensitive path";
    seen.add(key);
    if (!issue) {
      const file = join(root,path);
      const stat = lstatSync(file);
      if (!stat.isFile()) issue = "expected a regular file";
      else issue = checkContents(path, readFileSync(file));
    }
    if (issue) failures.push(JSON.stringify(path)+" — "+issue);
  }
  if (failures.length) throw new Error(failures.join("\n"));
  return {version:checkVersions(root), files:paths.length};
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  console.log(checkSource(fileURLToPath(new URL("../",import.meta.url))));
}
