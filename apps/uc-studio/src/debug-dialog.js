import { directDebugTransport } from "./direct-debug.js";
import {Channel, invoke} from "@tauri-apps/api/core";
import {debugTransport} from "./debug-transport.js";

let active;

export function closeDebugger() {
  active?.dialog.close();
  return active?.session.stop();
}

export function openDebugger(input) {
  if (active) return;
  const dialog = document.createElement("dialog");
  dialog.id = "debug-dialog";
  dialog.className = "modal";
  dialog.setAttribute("aria-label", input.direct ? "UC debugger" : "Python debugger");
  dialog.innerHTML = `
    <div class="graph-tools"><strong id="debug-title"></strong><span id="debug-state" role="status">Starting…</span>
      <button id="debug-stop">Stop</button><button id="debug-close">Close</button></div>
    <div class="graph-tools">
      <button data-debug="continue">Continue</button><button data-debug="next">Step over</button>
      <button data-debug="stepIn">Step into</button><button data-debug="stepOut">Step out</button>
      <button id="debug-pause">Pause</button></div>
    <div class="debug-layout">
      <section>
        <div class="graph-tools"><select id="debug-file" aria-label="Session source"></select>
          <span id="debug-position"></span></div>
        <div id="debug-code" tabindex="0" aria-label="Read-only debug snapshot"></div>
        <div class="graph-tools"><input id="debug-condition" aria-label="Breakpoint condition" placeholder="Optional condition, e.g. i == 2">
          <span id="debug-hint">Click a line number to toggle a breakpoint</span></div>
      </section>
      <aside>
        <strong>Call stack</strong><div id="debug-stack"></div>
        <strong>Locals</strong><pre id="debug-locals"></pre>
        <form id="debug-watch"><input aria-label="Local name" placeholder="Local name"><button>Watch</button></form>
        <pre id="debug-value"></pre>
      </aside>
    </div>
    <pre id="debug-output" tabindex="0" aria-label="Debug output"></pre>`;
  document.body.append(dialog);
  const el = name => dialog.querySelector("#debug-" + name);
  const code = el("code"), file = el("file"), status = el("state"), stack = el("stack");
  const controls = dialog.querySelectorAll("[data-debug]");
  let sources = [], revision = 0, selection = 0, frame, watch = "", sourceToken = 0;
  const pendingBreaks = new Set();
  const points = new Map(), texts = new Map();
  const session = (input.direct ? directDebugTransport : debugTransport)(invoke, handler => new Channel(handler), notify);
  active = {dialog, session};
  const {client} = session;
  const current = () => active?.session === session && dialog.open;
  const error = reason => {
    if (current() && client.phase !== "closed") status.textContent = String(reason);
  };
  function notify(event) {
    if (!current()) return;
    if (event.type === "process") {
      dialog.dataset.pid = String(event.pid);
      el("title").title = "Python process " + event.pid;
    } else if (event.type === "output") {
      const out = el("output");
      out.append(document.createTextNode(event.text));
      out.scrollTop = out.scrollHeight;
    } else if (event.type === "sources") {
      sources = event.sources;
      file.replaceChildren(...sources.map(s => new Option(s.path || s.name, s.sourceReference)));
    } else if (event.type === "state") {
      const paused = event.phase === "stopped";
      const token = ++revision;
      selection++;
      frame = null;
      stack.replaceChildren();
      el("locals").textContent = el("value").textContent = "";
      for (const button of controls) button.disabled = !paused;
      el("pause").disabled = event.phase !== "running";
      el("stop").disabled = ["closing","closed"].includes(event.phase);
      file.disabled = !paused;
      status.dataset.phase = event.phase;
      status.textContent = event.error || (paused ? "Paused · " + (event.text || event.reason) :
        event.phase === "closed" ? (event.exitCode == null ? "Stopped" : "Exited · " + event.exitCode) : event.phase);
      if (paused) void inspect(token).catch(error);
      else {
        sourceToken++;
        code.querySelector(".debug-current")?.classList.remove("debug-current");
        const mark = code.querySelector("mark");
        if (mark) mark.replaceWith(mark.textContent);
        el("position").textContent = "";
      }
    }
  }

  async function inspect(token) {
    const frames = await client.stack();
    if (!current() || token !== revision || !frames.length) return;
    for (const item of frames) {
      const button = document.createElement("button");
      button.textContent = item.name + " · " + item.source.name + ":" + item.line;
      button.onclick = () => select(item, button);
      stack.append(button);
    }
    select(frames[0], stack.firstChild);
  }

  function select(item, button) {
    const token = ++selection;
    frame = item;
    for (const b of stack.children) b.setAttribute("aria-pressed", String(b === button));
    el("locals").textContent = "";
    file.value = String(item.source.sourceReference);
    void showSource(item.source, item).catch(error);
    void client.locals(item.id).then(values => {
      if (token === selection) el("locals").textContent = values.map(v => v.name + " = " + v.value).join("\n") || "No locals";
    }).catch(e => { if (token === selection) error(e); });
    updateWatch();
  }

  function updateWatch() {
    el("value").textContent = watch ? watch + " · …" : "";
    if (!frame || !watch) return;
    const token = selection, name = watch;
    const show = value => {
      if (selection === token && name === watch) el("value").textContent = name + " = " + value;
    };
    void client.watch(frame.id, watch).then(show, reason => show(input.direct ? String(reason) : "unavailable"));
  }

  async function showSource(source, location) {
    const token = ++sourceToken, ref = source.sourceReference;
    if (!texts.has(ref)) texts.set(ref, (await client.source(ref)).split(/\r?\n/));
    if (token !== sourceToken || !current()) return;
    const rows = texts.get(ref);
    const line = location?.line || 1;
    const marks = points.get(ref) || new Map();
    points.set(ref, marks);
    el("position").textContent = location ? line + ":" + location.column : "Snapshot";
    code.replaceChildren();
    function paint(center) {
      code.replaceChildren();
      const from = Math.max(1, center - 120), to = Math.min(rows.length, center + 120);
      function page(label, next) {
        const button = document.createElement("button");
        button.textContent = label;
        button.onclick = () => paint(next);
        code.append(button);
      }
      if (from > 1) page("Earlier lines", Math.max(1, from - 120));
      for (let n = from; n <= to; n++) {
        const row = document.createElement("div");
        const number = document.createElement("button");
        number.textContent = n;
        number.disabled = !source.path;
        number.setAttribute("aria-label", "Breakpoint line " + n);
        number.setAttribute("aria-pressed", String(marks.has(n)));
        number.title = marks.get(n)?.condition || "Toggle breakpoint";
        number.onclick = async () => {
          if (client.phase !== "stopped" || token !== sourceToken || pendingBreaks.has(ref)) return;
          pendingBreaks.add(ref);
          const previous = marks.get(n);
          if (previous) marks.delete(n);
          else marks.set(n, {line:n, condition:el("condition").value.trim()});
          const list = [...marks.values()];
          try {
            const replies = await client.setBreakpoints(source, list);
            const reply = replies[list.findIndex(p => p.line === n)];
            if (!previous && !reply?.verified) marks.delete(n);
            if (token === sourceToken) el("hint").textContent = reply?.message || (marks.has(n) ? "Breakpoint · " + n : "Removed · " + n);
          } catch (e) {
            if (previous) marks.set(n, previous);
            else marks.delete(n);
            if (token === sourceToken) error(e);
          } finally {
            pendingBreaks.delete(ref);
          }
          if (Number(file.value) === ref) {
            const visible = code.querySelector('[aria-label="Breakpoint line ' + n + '"]');
            visible?.setAttribute("aria-pressed", String(marks.has(n)));
            if (visible) visible.title = marks.get(n)?.condition || "Toggle breakpoint";
          }
        };
        const text = rows[n-1];
        row.append(number);
        if (n === location?.line) {
          row.className = "debug-current";
          // Both DAP and JS count UTF-16 code units. Highlight the statement
          // token even when multiple stops share a UC line.
          const offset = location.column - 1;
          const rest = text.slice(offset);
          const mark = document.createElement("mark");
          mark.textContent = rest.match(/^[\p{L}\p{N}_]+/u)?.[0] || Array.from(rest)[0] || "";
          row.append(text.slice(0, offset), mark, rest.slice(mark.textContent.length));
        } else row.append(text);
        code.append(row);
      }
      if (to < rows.length) page("Later lines", Math.min(rows.length, to + 121));
      code.scrollTop = 0;
      code.querySelector(".debug-current mark")?.scrollIntoView({block:"center",inline:"nearest"});
    }
    paint(line);
  }

  file.onchange = () => {
    const source = sources.find(s => s.sourceReference === Number(file.value));
    if (source) void showSource(source, frame?.source.sourceReference === source.sourceReference ? frame : null).catch(error);
  };
  if (input.direct) {
    const field = el("watch").querySelector("input");
    field.setAttribute("aria-label","Watch UC expression");
    field.placeholder = "order.items[i].name";
    field.maxLength = 512;
  }
  el("watch").onsubmit = event => {
    event.preventDefault();
    watch = event.currentTarget.querySelector("input").value.trim();
    updateWatch();
  };
  for (const button of controls) button.onclick = () => {
    if (pendingBreaks.size) {
      el("hint").textContent = "Wait for breakpoint verification.";
      return;
    }
    void client.resume(button.dataset.debug).catch(error);
  };
  el("pause").onclick = () => client.pause().catch(error);
  el("stop").onclick = () => session.stop().catch(error);
  el("close").onclick = () => dialog.close();
  dialog.onclose = () => {
    active = null;
    dialog.remove();
    void session.stop().catch(() => {});
  };
  el("title").textContent = (input.direct ? "UC · " + input.target + " · " : "Python · ") + (input.selected || "main");
  dialog.showModal();
  notify({type:"state", phase:"starting"});
  void session.start(input).catch(error);
}
