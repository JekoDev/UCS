const frame = () => new Promise(resolve => requestAnimationFrame(() => resolve(performance.now())));
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));

function p95(values) {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.ceil(sorted.length * 0.95) - 1].toFixed(2);
}

export async function measureEditor({ openSource, getView, report }) {
  const stop = new AbortController();
  const interrupt = () => stop.abort();
  for (const event of ["pointerdown", "keydown", "beforeinput", "visibilitychange"]) {
    document.addEventListener(event, interrupt, { capture: true, signal: stop.signal });
  }
  try {
    await report("Editor benchmark started. Leave this window visible and idle.");
    for (const size of [64, 1024, 4096]) {
      if (stop.signal.aborted || document.querySelector("dialog[open]")) throw Error("interrupted");
      if (!await openSource("src/" + size + ".uc")) throw Error("fixture unavailable");
      const view = getView();
      const check = () => {
        if (stop.signal.aborted || document.hidden || getView() !== view || document.querySelector("dialog[open]")) {
          throw Error("interrupted");
        }
      };
      if (view.state.doc.line(1).text !== "// UC Studio benchmark") throw Error("unexpected fixture");
      await delay(1200);
      const dispatch = [];
      const frames = [];
      let pos = view.state.doc.line(1).to;
      for (let i = 0; i < 40; i++) {
        await frame();
        check();
        const start = performance.now();
        view.dispatch({
          changes: { from: pos, insert: "x" },
          selection: { anchor: ++pos },
          userEvent: "input.type",
        });
        dispatch.push(performance.now() - start);
        await frame();
        frames.push((await frame()) - start);
        await delay(35);
      }
      const gaps = [];
      let last = performance.now();
      const end = last + 1800;
      while (last < end) {
        const now = await frame();
        check();
        gaps.push(now - last);
        last = now;
      }
      if (view.state.doc.line(1).text !== "// UC Studio benchmark" + "x".repeat(40)) throw Error("unexpected edits");
      await report("Editor benchmark " + size + " KiB: dispatch p95 " + p95(dispatch) +
        " ms, two frames p95 " + p95(frames) + " ms, idle gap p95 " + p95(gaps) +
        " ms, max gap " + Math.max(...gaps).toFixed(2) + " ms");
    }
    await report("Editor benchmark finished. Discard the synthetic edits on exit.");
  } catch (error) {
    await report("Editor benchmark stopped: " + error.message);
  } finally {
    stop.abort();
  }
}
