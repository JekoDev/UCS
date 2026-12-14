// Historical outcomes only. Never persist output, drafts, arguments or tool paths.
const limit = 128 * 1024;
const key = root => "uc-studio:test-history:v1:" + root;
const outcomes = ["Passed", "Failed", "Timed out", "Error", "Unfinished"];
const count = n => Number.isSafeInteger(n) && n >= 0;

export function summarizeRun({names, target, draft, started, cancelled, error, results}, end = Date.now()) {
  const cases = [];
  let passed = 0, failed = 0;
  for (const name of names) {
    const result = results.get(name);
    const label = result?.label ?? "Unfinished";
    if (label === "Passed") passed++;
    else if (label !== "Unfinished") failed++;
    if (cases.length < 200) cases.push({
      name:name.length > 120 ? name.slice(0, 119) + "…" : name,
      label, ms:result?.ms ?? null,
    });
  }
  return {started, ms:Math.max(0, end - started), target, draft, passed, failed,
    unfinished:names.length - passed - failed, cases,
    state:cancelled ? "Cancelled" : error ? "Interrupted" : "Completed"};
}

export function readRuns(storage, root) {
  const text = storage.getItem(key(root));
  if (text === null) return [];
  if (text.length > limit) throw Error("Oversized history");
  const runs = JSON.parse(text);
  if (!Array.isArray(runs) || runs.length > 30 || !runs.every(run =>
    run && count(run.started) && run.started <= 8640000000000000 && count(run.ms) &&
    ["python","rust","javascript"].includes(run.target) && typeof run.draft === "boolean" &&
    ["Cancelled","Interrupted","Completed"].includes(run.state) &&
    [run.passed, run.failed, run.unfinished].every(count) &&
    Array.isArray(run.cases) && run.cases.length === Math.min(200, run.passed + run.failed + run.unfinished) &&
    run.cases.every(item => item && typeof item.name === "string" && item.name.length <= 120 &&
      outcomes.includes(item.label) && (item.ms === null || count(item.ms)))
  )) throw Error("Invalid history");
  return runs;
}

export function saveRun(storage, root, run) {
  const runs = [summarizeRun(run), ...readRuns(storage, root).slice(0, 29)];
  let text = JSON.stringify(runs);
  while (text.length > limit && runs.length > 1) {
    runs.pop();
    text = JSON.stringify(runs);
  }
  if (text.length > limit) throw Error("Oversized run");
  storage.setItem(key(root), text);
}

export function clearRuns(storage, root) {
  storage.removeItem(key(root));
}

export function historyDialog(dialog, workspace) {
  const list = dialog.querySelector("#past-runs");
  const detail = dialog.querySelector("#past-cases");
  const clear = dialog.querySelector("#clear-test-history");
  const note = dialog.querySelector("#test-history-note");
  function render() {
    list.replaceChildren();
    detail.replaceChildren();
    clear.disabled = false;
    let runs;
    try { runs = readRuns(localStorage, workspace()); }
    catch {
      note.textContent = "Could not read local history. Clear it to start again.";
      return;
    }
    clear.disabled = !runs.length;
    note.textContent = runs.length ? "Past runs only. Source files may have changed. Output is not stored." : "No recorded tests for this project.";
    for (const run of runs) {
      const row = document.createElement("button");
      row.className = "source-history-version";
      const title = document.createElement("strong");
      title.textContent = run.target + " · " + run.state + (run.draft ? " · draft" : "");
      const time = document.createElement("time");
      time.textContent = new Date(run.started).toLocaleString() + " · " + run.ms + " ms";
      const summary = document.createElement("div");
      summary.textContent = run.passed + " passed · " + run.failed + " failed" +
        (run.unfinished ? " · " + run.unfinished + " unfinished" : "");
      row.append(title, time, summary);
      row.onclick = () => {
        for (const item of list.children) item.setAttribute("aria-pressed", String(item === row));
        detail.replaceChildren();
        for (const item of run.cases) {
          const line = document.createElement("div");
          const name = document.createElement("code");
          name.textContent = item.name;
          const status = document.createElement("strong");
          status.textContent = item.label + (item.ms === null ? "" : " · " + item.ms + " ms");
          status.dataset.outcome = item.label === "Passed" ? "passed" : item.label === "Unfinished" ? "" : "failed";
          line.append(name, status);
          detail.append(line);
        }
        const omitted = run.passed + run.failed + run.unfinished - run.cases.length;
        if (omitted) detail.append(omitted + " more cases included in totals only.");
        detail.scrollTop = 0;
      };
      list.append(row);
    }
    list.firstElementChild?.click();
  }
  clear.onclick = () => {
    if (!window.confirm("Clear all saved test results for this project?")) return;
    try { clearRuns(localStorage, workspace()); render(); }
    catch { note.textContent = "Could not clear local test history."; }
  };
  dialog.querySelector("#close-test-history").onclick = () => dialog.close();
  return () => {
    if (!workspace()) return;
    render();
    if (!dialog.open) dialog.showModal();
  };
}
