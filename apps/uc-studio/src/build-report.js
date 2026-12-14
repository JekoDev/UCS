const labels = new Map([
  ["created", "created"], ["updated", "updated"], ["removed", "removed"],
  ["manifestOnly", "manifest only"], ["unchanged", "unchanged"],
]);

export function describeBuild({ success, stdout, stderr, exit_code }) {
  const raw = [stdout, stderr].filter(Boolean).join("\n");
  if (!success) {
    const summary = "Generation stopped (exit " + exit_code + ").";
    return { summary, log: raw || summary };
  }
  let changes;
  try { changes = JSON.parse(stdout).changes; } catch { /* Older compiler output. */ }
  if (!Array.isArray(changes) || !changes.length ||
      changes.some(row => !labels.has(row?.change) || typeof row.path !== "string")) {
    return { summary: "Generation completed.", log: raw || "Generation completed." };
  }
  const counts = new Map();
  const details = [];
  for (const { path, change } of changes) {
    counts.set(change, (counts.get(change) || 0) + 1);
    if (change !== "unchanged" && change !== "manifestOnly" && details.length < 20) {
      details.push(labels.get(change) + "  " + path);
    }
  }
  const total = changes.length - (counts.get("unchanged") || 0) - (counts.get("manifestOnly") || 0);
  if (total > details.length) details.push("… and " + (total - details.length) + " more");
  const summary = counts.get("unchanged") === changes.length ? "All outputs are up to date."
    : [...labels].filter(([key]) => counts.has(key))
      .map(([key, label]) => counts.get(key) + " " + label).join(" · ");
  return { summary, log: [summary, ...details, stderr].filter(Boolean).join("\n") };
}
