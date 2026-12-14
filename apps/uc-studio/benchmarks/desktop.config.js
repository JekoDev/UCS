import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import config from "../vite.config.js";

const parent = resolve("target");
mkdirSync(parent, { recursive: true });
const root = mkdtempSync(join(parent, "editor-benchmark-"));
mkdirSync(join(root, "src"));
writeFileSync(join(root, "uc.project"),
  "UC-PROJECT 3\ntarget=python\nsourceRoot=src\noutput=build/main.py\nsplit=single\n");
for (const size of [64, 1024, 4096]) {
  const header = "// UC Studio benchmark\nfn " + (size === 64 ? "main" : "sample" + size) + "() {\n";
  const row = '    print("sample"); // ' + "x".repeat(103) + "\n";
  writeFileSync(join(root, "src", size + ".uc"), header + row.repeat(size * 8) + "}\n");
}
console.log("Desktop benchmark fixture", root);

export default {
  ...config,
  define: { "import.meta.env.UC_BENCHMARK_ROOT": JSON.stringify(root) },
  build: { ...config.build, outDir: "target/benchmark-dist" },
};
