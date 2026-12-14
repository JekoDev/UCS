// Close requests can arrive between polls. Never send obsolete paths to
// the native watcher, which validates the entire batch against the project.
export async function unavailableOnClose(project, entries, revisions) {
  const missing = new Set();
  const paths = new Set(project.files);
  const included = [];
  for (const entry of entries) {
    if (entry.kind !== "source") continue;
    if (!paths.has(entry.path) || entry.diskStatus === "unavailable") missing.add(entry);
    else included.push(entry);
  }
  for (let i = 0; i < included.length; i += 16) {
    const batch = included.slice(i, i + 16);
    let tokens;
    try { tokens = await revisions(project.root, batch.map(entry => entry.path)); }
    catch { tokens = []; }
    batch.forEach((entry, index) => {
      if (!tokens[index]) missing.add(entry);
    });
  }
  return missing;
}

// A revision is only a hint to reread. Compare the exact saved text, never
// the draft. Do not retain or apply file contents in the background.
export function sourcePoller(current, documents, revisions, read, notify) {
  const known = new WeakMap();
  let cursor = 0;
  let running = false;
  return async () => {
    const project = current();
    if (!project || running) return;
    const sources = [...documents.values()].filter(entry => entry.kind === "source");
    if (!sources.length) return;
    const batch = Array.from({length:Math.min(16, sources.length)}, (_, i) => {
      const entry = sources[(cursor + i) % sources.length];
      return {entry, path:entry.path, saved:entry.savedText};
    });
    cursor = (cursor + batch.length) % sources.length;
    running = true;
    try {
      const paths = batch.map(item => item.path).filter(path => project.files.includes(path));
      const tokens = paths.length ? await revisions(project.root, paths) : [];
      if (current() !== project || tokens.length !== paths.length) return;
      const byPath = new Map(paths.map((path, i) => [path, tokens[i]]));
      const updates = [];
      for (const {entry, path, saved} of batch) {
        const previous = known.get(entry);
        const token = byPath.get(path) ?? null;
        if (previous?.token === token && previous?.saved === saved && previous?.path === path &&
            previous.status === (entry.diskStatus || "")) continue;
        let status = "unavailable";
        if (token !== null) {
          try { status = await read(path) === saved ? "" : "changed"; }
          catch { /* Retry a transient read failure on the next pass. */ }
        }
        if (current() !== project) return;
        updates.push({entry, path, saved, token, status});
      }
      const changed = [];
      for (const {entry, path, saved, token, status} of updates) {
        if (documents.get(entry.key) !== entry || entry.path !== path || entry.savedText !== saved) continue;
        if (status === "unavailable" && token !== null) known.delete(entry);
        else known.set(entry, {token, saved, path, status});
        if ((entry.diskStatus || "") === status) continue;
        entry.diskStatus = status;
        changed.push(entry);
      }
      if (changed.length) notify(changed);
    } finally { running = false; }
  };
}
