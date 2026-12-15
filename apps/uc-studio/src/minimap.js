import { EditorView, ViewPlugin } from "@codemirror/view";

const columns = 88;
const maxRows = 720;

export function mapHeight(lines, available) {
  return Math.min(available, lines * 4);
}

export function lineAtRatio(ratio, lines) {
  return 1 + Math.round(Math.max(0, Math.min(1, ratio)) * (lines - 1));
}

// Bound both the number of lookups and the amount of text read per lookup.
export function sampleRows(doc, height) {
  const count = Math.min(maxRows, Math.max(1, Math.floor(height)), doc.lines);
  const rows = [];
  for (let i = 0; i < count; i++) {
    const number = lineAtRatio(i / Math.max(1, count - 1), doc.lines);
    const { from, to } = doc.line(number);
    const text = doc.sliceString(from, Math.min(to, from + columns)).replaceAll("\t", "    ").slice(0, columns);
    rows.push(text);
  }
  return rows;
}

export function visibleBand(first, last, lines, height) {
  const size = Math.min(height, Math.max(4, (last - first + 1) * height / lines));
  return { top: Math.min(height - size, (first - 1) * height / lines), size };
}

function paint(canvas, doc, height) {
  const rows = sampleRows(doc, height);
  canvas.width = columns;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const theme = getComputedStyle(canvas);
  const accent = theme.getPropertyValue("--ui-accent").trim() || "#ade295";
  const muted = theme.getPropertyValue("--ui-muted").trim() || "#72867f";
  const step = height / rows.length;
  rows.forEach((text, i) => {
    ctx.fillStyle = /^\s*(?:export\s+)?(?:fn|def|function|class)\b/.test(text) ? accent : muted;
    for (const token of text.matchAll(/\S+/g)) {
      ctx.fillRect(token.index, Math.floor(i * step), token[0].length, step >= 3 ? 2 : 1);
    }
  });
}

export function minimap(host) {
  return ViewPlugin.define(view => {
    const rail = document.createElement("div");
    rail.className = "uc-minimap";
    rail.tabIndex = 0;
    rail.setAttribute("role", "slider");
    rail.setAttribute("aria-label", "Document minimap, line number");
    rail.setAttribute("aria-orientation", "vertical");
    rail.setAttribute("aria-valuemin", "1");
    const canvas = document.createElement("canvas");
    const band = document.createElement("div");
    rail.append(canvas, band);
    host.append(rail);

    let frame, timer, dragFrame, dragging = false, disposed = false;
    function measure() {
      frame = 0;
      if (disposed || !rail.clientHeight) return;
      const { doc } = view.state;
      const scroll = view.scrollDOM;
      const top = Math.max(0, scroll.scrollTop - view.documentPadding.top);
      const first = doc.lineAt(view.lineBlockAtHeight(top).from).number;
      const last = doc.lineAt(view.lineBlockAtHeight(top + scroll.clientHeight).to).number;
      const height = mapHeight(doc.lines, rail.clientHeight);
      const { top: y, size } = visibleBand(first, last, doc.lines, height);
      canvas.style.height = height + "px";
      band.style.transform = "translateY(" + y + "px)";
      band.style.height = size + "px";
      rail.setAttribute("aria-valuemax", String(doc.lines));
      rail.setAttribute("aria-valuenow", String(doc.lineAt(view.state.selection.main.head).number));
    }
    function schedule() {
      if (!frame) frame = requestAnimationFrame(measure);
    }
    function redraw(delay) {
      clearTimeout(timer);
      timer = setTimeout(() => {
        if (!disposed && rail.clientHeight) paint(canvas, view.state.doc, mapHeight(view.state.doc.lines, rail.clientHeight));
      }, delay);
      schedule();
    }
    function jump(line) {
      const anchor = view.state.doc.line(line).from;
      view.dispatch({ selection: { anchor }, effects: EditorView.scrollIntoView(anchor, { y: "center" }) });
    }
    function seek(event) {
      const bounds = canvas.getBoundingClientRect();
      if (bounds.height) jump(lineAtRatio((event.clientY - bounds.top) / bounds.height, view.state.doc.lines));
    }
    rail.onpointerdown = event => {
      if (event.button !== 0 || !event.isPrimary) return;
      event.preventDefault();
      rail.setPointerCapture(event.pointerId);
      dragging = true;
      seek(event);
    };
    rail.onpointermove = event => {
      if (!dragging || !rail.hasPointerCapture(event.pointerId)) return;
      cancelAnimationFrame(dragFrame);
      dragFrame = requestAnimationFrame(() => seek(event));
    };
    rail.onlostpointercapture = () => { dragging = false; if (!disposed) view.focus(); };
    rail.onkeydown = event => {
      const { doc, selection } = view.state;
      const current = doc.lineAt(selection.main.head).number;
      const line = new Map([["Home", 1], ["End", doc.lines], ["ArrowUp", current - 1],
        ["ArrowDown", current + 1], ["PageUp", current - 20], ["PageDown", current + 20]]).get(event.key);
      if (line === undefined) return;
      event.preventDefault();
      jump(Math.min(doc.lines, Math.max(1, line)));
    };
    const observer = new ResizeObserver(() => redraw(0));
    const refresh = () => redraw(0);
    window.addEventListener("ucs-appearance", refresh);
    observer.observe(rail);
    view.scrollDOM.addEventListener("scroll", schedule);
    return {
      update(update) {
        if (update.docChanged) redraw(160);
        else if (update.geometryChanged || update.selectionSet || update.viewportChanged) schedule();
      },
      destroy() {
        disposed = true;
        window.removeEventListener("ucs-appearance", refresh);
        observer.disconnect();
        view.scrollDOM.removeEventListener("scroll", schedule);
        clearTimeout(timer);
        cancelAnimationFrame(frame);
        cancelAnimationFrame(dragFrame);
        rail.remove();
      },
    };
  });
}
