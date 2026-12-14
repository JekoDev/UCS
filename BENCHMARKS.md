# Benchmarks and research measurements

## Live split latency on Windows, 13 December 2026

Run `npm run test:preview:windows` from `apps/uc-studio`. The hidden WebView2 test replaces the last character of a UC greeting eleven times, waiting for each ordinary typing change to reach the Python side pane before dispatching the next. A DOM observer checks the CodeMirror document and the rendered line. The timer starts immediately before dispatch. It includes the typing delay, IPC, compiler and editor update. It excludes physical input, monitor presentation and real-world project load.

| Delay policy | Median after two warmups | Nine measured edits in ms | Matching DOM updates |
|---|---:|---|---:|
| Fixed 400 ms | 408 ms | 407, 408, 408, 409, 409, 408, 408, 407, 408 | 11 of 11 |
| Adaptive 90–400 ms | 99 ms | 99, 100, 99, 101, 99, 99, 98, 97, 98 | 11 of 11 |

Both runs used the same single-file Python project and test driver. The regression test requires correct content and records latency without imposing a machine-specific timing threshold.

### Continuous typing

The Windows test also replaces the greeting suffix 36 times at requested 45 ms intervals without waiting for validation. Before bounding the debounce, the Python pane showed no intermediate value. With a 420 ms scheduling limit it displayed `burst9`, `burst19` and `burst29` during typing, then `burst35` and the restored greeting. The regression test requires at least one intermediate value, the final edit and the restoration. The separate single-edit median remained 99 ms. A busy compiler or event loop can delay rendering, and superseded responses are discarded.

## Repeated edits across targets on Windows, 13 December 2026

Set `UC_BENCH_PARSE=1` and run `cargo test --release --locked --offline -p uc-core --lib multi_target_edit_matches -- --nocapture`. The test changes a string in main alongside 256 unchanged single-function sources. It alternates which compiler path runs first, discards two warmups, then times 30 edits per path. Every sample generates Python, JavaScript and Rust in memory and checks byte equality between paths.

| Syntax reuse | Median per edit | 95th percentile |
|---|---:|---:|
| Off | 6.618 ms | 7.941 ms |
| On | 5.375 ms | 6.456 ms |

These are compiler times for this fixture. They exclude workspace reads, IPC, editor debounce and rendering. The first compilation incurs a cache fill cost.

## Split output fingerprints on Windows, 13 December 2026

The release CLI processed one source with a 1 MiB comment and 65 functions under a version 5 source root with function splitting for Python, JavaScript and Rust. After warmup, five alternating samples per binary included process startup and JSON transport. Median plan time fell from 606 to 366 ms. An unchanged build took 1,031 ms before and 695 ms after sharing the source fingerprint. These results measure the CLI on this fixture only.

All 406 output and manifest files retained their hashes and timestamps on repeat builds. Changing the greeting in main updated three generated functions and all 203 project fingerprints in the sidecar files. The regression test `split_rebuild_preserves_unchanged_files_and_refreshes_main_for_every_target` checks this behavior on a smaller fixture.

## Live project resolution on Windows, 13 December 2026

Set `UC_BENCH_RESOLUTION=1` and run `cargo test --locked --offline --release -p uc --test cli live_project_resolution -- --nocapture`. The test uses a three-target version 5 manifest and alternates the order of two paths. After two warmups, it compares 30 samples per path and verifies the resolved source list and target paths every time. The CLI measurement includes startup and JSON transport. Both paths read the manifest and inspect the source directory. No source parsing, code generation, WebView IPC or rendering is timed.

| UC files | CLI median (ms) | In-process median (ms) | CLI p95 (ms) | In-process p95 (ms) |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 7.01 | 0.79 | 8.21 | 1.06 |
| 128 | 27.69 | 20.60 | 31.55 | 24.02 |

## Editor buffers on Windows, 13 December 2026

Run `node apps/uc-studio/benchmarks/editor-buffer.js` from the repository root with Studio dependencies installed. This local run used Node.js 24.13.1 on Windows x64, Intel Core i7-14700K. Each variant performed four bursts of 25 single-character insertions near the beginning of a synthetic multiline source after warmup. The benchmark alternates variant order and checks the final text. Timings are milliseconds.

| Approximate size | Eager edit p95 | Deferred edit p95 | Deferred final read, mean | Previous hash, median | Current hash, median |
| --- | ---: | ---: | ---: | ---: | ---: |
| 64 KiB | 0.337 | 0.026 | 0.141 | 1.722 | 0.334 |
| 1 MiB | 1.805 | 0.024 | 0.949 | 24.696 | 5.616 |
| 4 MiB | 6.407 | 0.029 | 1.884 | 105.806 | 22.948 |

Eager edits convert the entire CodeMirror document to a string on every change. Deferred edits retain the immutable document and convert it once at the end of each burst. Each hash measurement includes UTF-8 encoding and reports the median of five uncached calls after warmup. Studio caches the hash until the saved content changes. These measurements exclude rendering, syntax analysis, IPC, language services and disk writes. End-to-end desktop latency remains unmeasured.

## Desktop benchmark

From `apps/uc-studio`, run `npm run benchmark:desktop` to build a separate app under `target/benchmark-native/release`. On Windows, launch its `uc-studio.exe` with its adjacent compiler folder intact. The binary references a temporary three-source project created at build time under `target/editor-benchmark-*`. It uses a separate configuration directory and leaves the regular Studio session alone.

Keep the window visible and idle. Keyboard or pointer input, visibility changes and open dialogs invalidate the run. The app inserts 40 characters into the first comment of each source, reports each result to the Studio console and records it in the benchmark app's log. On Windows see `%APPDATA%/com.leafypaw.ucstudio.benchmark/logs/uc-studio.jsonl`. Discard the synthetic edits when closing.

Dispatch measures the synchronous CodeMirror transaction. The second sample waits for two animation frame callbacks and includes display scheduling. The last sample tracks gaps between callbacks over the following 1.8 seconds while validation and recovery can run. These figures exclude physical keyboard latency and cannot establish the exact moment pixels appear. The first interactive run was interrupted before any valid measurements. An isolated Windows build was verified to leave the regular release executable byte-identical.

## Function-split preview across three targets

Run `cargo run --locked --release -p uc-core --example split_preview`. Each source defines one function. After one warmup, each sample changes the literal in main and compiles Python, JavaScript and Rust in sequence through the same bounded parse cache. Timing includes generated strings and their disposal. It excludes disk writes, Studio IPC and rendering.

On Windows x64 (Intel family 6 model 183, rustc 1.99.1, rustc -O), the same harness ran against the previous and indexed compiler in order ABBAAB twice. Values are medians of six run medians, each based on 11 edits.

| Sources | Previous (ms) | Indexed (ms) |
|---:|---:|---:|
| 257 | 6.97 | 6.90 |
| 1,025 | 44.71 | 34.57 |
| 2,049 | 111.91 | 80.10 |

Wall times varied substantially. At 2,049 sources the previous run medians ranged from 94 to 136 ms and indexed runs from 70 to 235 ms. The small project shows no clear improvement. This measures a compiler workload only. It gives no guarantee for UI latency or a single-file project.

## Live preview transfer size

The Studio native test `preview_transfer_compares_real_split_bodies_and_resends_after_skipped_reply` compiles 32 helper functions and main for Python, JavaScript and Rust in function-split mode. Changing the suffix from xx to xD produced 275,443 bytes as full JSON and 24,999 bytes using the preceding revision. Reconstructed outputs matched the full response exactly. This excludes IPC framing, compilation and rendering time.

The native cache holds one revision of up to 8,192 output texts totalling at most 32 MiB plus allocation overhead. Above either limit Studio sends full output. A workspace change clears the cache. Paths and dependencies are always sent. The editor accepts omitted bodies only with the matching revision and output index. Disk generation and conflict checks do not use this cache.

## Future measurements

Future compiler benchmarks should record source size, cold/warm compile time, memory, generated output size, and incremental invalidation correctness. Compare only equivalent projects and report hardware/toolchain versions.

The optional AI research question is whether a small model plus UC and semantic tools can complete equivalent tasks with fewer tokens/resources while preserving correctness. No model compression, quality improvement, or speedup is claimed. A later benchmark must compare native-language baselines and UC-assisted variants on the same tasks, tests, model/provider settings, and retry budget; publish task success, compile/test success, semantic review, tokens, latency, RAM/VRAM, and model size.
