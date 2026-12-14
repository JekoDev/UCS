// Keep live text, source tabs and active validation tied to the same snapshot.
export function mergeDiskStatus(snapshot, change) {
  const outputs = change.outputs ?? [];
  const obsolete = change.obsolete ?? [];
  const samePaths = (before, after) => before.length === after.length &&
    before.every((file, i) => file.path === after[i].path);
  if (change.refresh || !samePaths(snapshot.outputs, outputs) ||
      !samePaths(snapshot.obsolete ?? [], obsolete)) return false;
  outputs.forEach(({status, conflict}, i) => {
    Object.assign(snapshot.outputs[i], { status, conflict });
  });
  snapshot.obsolete = obsolete;
  snapshot.reverse_checkpoint = change.reverse_checkpoint;
  return true;
}

export function outputPoller(current, poll, show) {
  let running = false;
  let previous;
  let acknowledged = 0;
  let failed = false;
  return async () => {
    const snapshot = current();
    if (running || !snapshot?.output_watch || !snapshot.plan_valid) return;
    if (previous !== snapshot) {
      previous = snapshot;
      acknowledged = 0;
      failed = false;
    }
    if (failed) return;
    running = true;
    try {
      let change;
      try {
        change = await poll({ watch:snapshot.output_watch, acknowledged });
      } catch {
        if (current() === snapshot) {
          failed = true;
          show("Output checks unavailable. Refresh the saved plan.");
        }
        return;
      }
      // A discarded response is intentionally not acknowledged.
      if (!change || current() !== snapshot) return;
      acknowledged = change.revision;
      show(mergeDiskStatus(snapshot, change)
        ? "Disk changes detected · output status refreshed"
        : "Project layout changed or unavailable. Refresh the saved plan.");
    } finally { running = false; }
  };
}
