export function visibleTests(cases, query) {
  const filter = query.trim().toLowerCase();
  return cases.filter(test => (test.name + " " + test.path).toLowerCase().includes(filter));
}

export function batchReport(names) {
  const results = new Map();
  let passed = 0, failed = 0, remaining = 512 * 1024;
  return {
    results,
    record({name, report, error}) {
      if (names[results.size] !== name || results.has(name)) throw Error("Unexpected test result");
      const label = error ? "Error" : report.passed ? "Passed" : report.status === "Timed out" ? "Timed out" : "Failed";
      if (label === "Passed") passed++;
      else failed++;
      const detail = error || [report.stdout, report.stderr, report.passed ? "" : report.status].filter(Boolean).join("\n");
      const text = detail.slice(0, remaining);
      remaining -= text.length;
      const duration = report ? " · " + report.elapsed_ms + " ms" : "";
      results.set(name, {label, ms:report?.elapsed_ms ?? null, origin:report?.origin, title:label + " · " + name + duration,
        detail:text + (text.length < detail.length ? "\n[batch output limit reached]" : "")});
    },
    summary() {
      const pending = names.length - results.size;
      return passed + " passed · " + failed + " failed" + (pending ? " · " + pending + " unfinished" : "");
    },
    get outcome() { return failed ? "failed" : results.size === names.length ? "passed" : ""; },
  };
}
