import { otherSources } from "./source-document.js";

// For visible split previews, leave two validation durations of idle time.
// React to expensive edits immediately and recover gradually after a spike.
export function splitDelay(previous, elapsed) {
  return Math.min(400, Math.max(90, Math.ceil(previous * 0.75), Math.ceil(elapsed * 2)));
}

// Keep typing debounced, but start the latest request as soon as the user
// opens the preview. A request already in flight must not be restarted.
export function previewTimer(enqueue, clock = globalThis) {
  let pending;
  function cancel() {
    if (pending) clock.clearTimeout(pending.timer);
    pending = undefined;
  }
  function flush() {
    if (!pending) return;
    const { job } = pending;
    cancel();
    enqueue(job);
  }
  function schedule(job, delay, maxWait = Infinity) {
    // Keep the burst deadline across edits. A flush or cancellation starts
    // a fresh burst, and non-split diagnostics retain their idle-only delay.
    const now = clock.performance.now();
    const deadline = maxWait === Infinity ? Infinity : Math.min(pending?.deadline ?? Infinity, now + maxWait);
    cancel();
    const wait = Math.max(0, Math.min(delay, deadline - now));
    pending = { job, deadline, timer: clock.setTimeout(flush, wait) };
  }
  return { schedule, cancel, flush };
}

// Manual generation and live edits share one compiler slot. A replaced
// request resolves without a result so its caller cannot proceed to save.
export function validationQueue(run) {
  let running = false;
  let pending;
  async function drain(next) {
    running = true;
    while (next) {
      try {
        next.resolve(await run(next.job));
      } catch (error) {
        next.reject(error);
      }
      next = pending;
      pending = undefined;
    }
    running = false;
  }
  return job => new Promise((resolve, reject) => {
    const next = { job, resolve, reject };
    if (!running) return void drain(next);
    pending?.resolve();
    pending = next;
  });
}

// Keep validation tied to the exact set of dirty buffers the compiler received.
export function validationInput(documents, source) {
  const overrides = otherSources(documents, source, true);
  const contents = source.text;
  const dirty = source.dirty;
  const paths = Object.keys(overrides);
  return {
    args: { relativePath: source.path, contents, overrides, preview: dirty || paths.length > 0 },
    isCurrent() {
      if (documents.get(source.key) !== source || source.dirty !== dirty || source.text !== contents) return false;
      let count = 0;
      for (const entry of documents.values()) {
        if (entry === source || entry.kind !== "source" || !entry.dirty) continue;
        if (overrides[entry.path] !== entry.text) return false;
        count++;
      }
      return count === paths.length;
    },
  };
}

const revisions = new WeakMap();
export function previewBase(files) {
  return revisions.get(files) ?? null;
}

export function previewResult(previous, {diagnostics, outputs, preview_base, preview_revision}) {
  const error = diagnostics.find(item => item.severity === "error");
  if (error) {
    return { files: previous, pathsChanged: false, label: "Preview paused", error };
  }
  if (preview_base && preview_base !== previewBase(previous)) throw new Error("Preview revision mismatch");
  for (const [index, output] of outputs.entries()) {
    if (output.contents === null && preview_base) output.contents = previous[index]?.contents;
    if (typeof output.contents !== "string") throw new Error("Missing preview contents");
  }
  if (preview_revision) revisions.set(outputs, preview_revision);
  const pathsChanged = !previous || outputs.length !== previous.length ||
    outputs.some((item, index) => item.path !== previous[index].path);
  return { files: outputs, pathsChanged, label: "", error: null };
}

// A slow compiler can finish between two keystrokes while a newer check
// is queued. Only the read-only split may display this intermediate frame.
export function splitFrame(previous, saved, result) {
  const { files, error } = previewResult(previous, result);
  if (error) return null;
  const baseline = previous ?? saved;
  if (files.length !== baseline.length || files.some((file, i) =>
    file.path !== baseline[i].path || file.target !== baseline[i].target)) return null;
  return previewFiles(saved, files);
}

export function previewWarning(error, hasOutput, sourcePath) {
  if (!error) return null;
  const location = [sourcePath, error.line, error.column].filter(Boolean).join(":");
  return {
    title: hasOutput ? "Showing last valid code" : "No valid preview",
    detail: [location, error.target, error.code, error.message].filter(Boolean).join(" · "),
  };
}

// The on-disk plan owns write permissions and conflicts. Live output is display-only.
export function previewFiles(saved, live) {
  if (!live) return saved;
  return live.map(output => ({ ...output, status: "live" }));
}

// Compare generated code only. Ownership, obsolete files and manifests are
// resolved by the saved project plan and never inferred from editor buffers.
export function livePlanChanges(saved, live) {
  if (!live) return [];
  const baseline = new Map(saved.filter(file => file.symbol !== "generated-file-manifest")
    .map(file => [file.path, file.contents]));
  const changes = [];
  for (const { path, contents, symbol } of live) {
    if (symbol === "generated-file-manifest") continue;
    if (!baseline.has(path)) changes.push({ path, status: "added" });
    else if (baseline.get(path) !== contents) changes.push({ path, status: "changed" });
    baseline.delete(path);
  }
  for (const path of baseline.keys()) changes.push({ path, status: "absent" });
  return changes;
}

// Keep unchanged runtime code in CodeMirror's tree so a small string edit
// doesn't force syntax highlighting and layout of the entire generated file.
export function previewEdit(before, after) {
  let from = 0;
  const end = Math.min(before.length, after.length);
  while (from < end && before.charCodeAt(from) === after.charCodeAt(from)) from++;
  if (from && /[\uD800-\uDBFF]/.test(before[from - 1])) from--;
  let to = before.length;
  let next = after.length;
  while (to > from && next > from && before.charCodeAt(to - 1) === after.charCodeAt(next - 1)) {
    to--;
    next--;
  }
  if (to < before.length && /[\uDC00-\uDFFF]/.test(before[to])) {
    to++;
    next++;
  }
  return { from, to, insert: after.slice(from, next) };
}

export function syncPreviewTabs(documents, outputs, activeKey, view) {
  const byPath = new Map(outputs.map(output => [output.path, output]));
  for (const entry of documents.values()) {
    if (entry.kind !== "output") continue;
    const output = byPath.get(entry.path);
    entry.unavailable = !output;
    const contents = output?.contents ?? "";
    if (entry.text === contents) continue;
    const previous = entry.text;
    entry.text = contents;
    if (entry.key !== activeKey || !view) continue;
    const { doc, selection } = view.state;
    const old = doc.lineAt(selection.main.head);
    const changes = previewEdit(previous.replaceAll("\r\n", "\n"), contents.replaceAll("\r\n", "\n"));
    const next = view.state.changes(changes).apply(doc);
    const line = next.line(Math.min(old.number, next.lines));
    view.dispatch({
      changes,
      selection: { anchor: Math.min(line.to, line.from + selection.main.head - old.from) },
    });
  }
}
