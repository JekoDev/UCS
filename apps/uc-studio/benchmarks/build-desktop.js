import { resolve } from "node:path";
import { run } from "@tauri-apps/cli";

// Keep both Tauri's output discovery and Cargo's build in a separate tree.
// The compiler resource still comes from the workspace's regular target folder.
process.env.CARGO_TARGET_DIR = resolve("target", "benchmark-native");
await run(["build", "--no-bundle", "--config", "benchmarks/desktop.conf.json"]);
