import { MergeView } from "@codemirror/merge";
import { EditorView, lineNumbers } from "@codemirror/view";
import { isolateHistory } from "@codemirror/commands";
import { editorAccess, ucLanguage } from "./uc-language.js";
import { codeColors, previewLanguage, highlightPreview } from "./preview-language.js";

export function restoreChunk(view, original, saved, chunk) {
  if (!chunk || view.state.readOnly || view.state.doc !== original) return false;
  const changes = chunk.changes.map(change => ({
    from: chunk.fromB + change.fromB,
    to: chunk.fromB + change.toB,
    insert: saved.slice(chunk.fromA + change.fromA, chunk.fromA + change.toA),
  }));
  view.dispatch({ changes, annotations: isolateHistory.of("full"), userEvent: "input.restore" });
  return true;
}

export function compare(dialog, { path, before, after, target, restore, reverse = false, undo = false, finish = false, diskReview, framework }) {
  // Hidden WebViews can defer the previous close event until the next frame.
  if (!dialog.open) dialog.onclose?.();
  const find = id => dialog.querySelector("#compare-" + id);
  const source = reverse || Boolean(restore || diskReview);
  find("path").textContent = path;
  find("left").textContent = finish ? "On disk" : source ? "Saved source" : "Saved plan";
  find("right").textContent = finish ? "Generated from UC" : undo ? "Before import" : reverse ? "Proposed UC" : source ? "Current editor" : "Live output";
  if (framework) {
    find("left").textContent = path === "uc.project" ? "Current framework line" : "Current file";
    find("right").textContent = path === "uc.project" ? "Proposed framework line" : "Proposed template";
  }
  if (diskReview) {
    find("left").textContent = diskReview.left ?? "Current editor";
    find("right").textContent = diskReview.right ?? "On disk";
    find("restore").textContent = diskReview.label;
  }
  find("restore").hidden = !restore && !diskReview;
  const pane = (doc, side) => ({
    doc,
    extensions: [
      editorAccess(false), lineNumbers(), EditorView.lineWrapping,
      EditorView.contentAttributes.of({ tabindex: "0", "aria-label": find(side).textContent }),
      EditorView.theme({ "&": { color: "var(--ui-text, #dce4e2)", backgroundColor: "var(--ui-panel, #151a1c)" },
        ".cm-gutters": { backgroundColor: "var(--ui-panel, #151a1c)", color: "var(--ui-muted, #819087)" } }, { dark: true }),
      source ? [ucLanguage, codeColors] : previewLanguage,
    ],
  });
  const host = find("host");
  dialog.showModal();
  let merge;
  try {
    merge = new MergeView({
      parent: host, a: pane(before, "left"), b: pane(after, "right"),
      diffConfig: { scanLimit: 500, timeout: 150 },
    });
  } catch (error) {
    dialog.close();
    host.replaceChildren();
    throw error;
  }
  let active = true;
  let index = 0;
  const count = merge.chunks.length;
  function move(delta) {
    if (!count) {
      find("position").textContent = "No text changes";
      return;
    }
    index = (index + delta + count) % count;
    const chunk = merge.chunks[index];
    const first = merge.b.state.doc.lineAt(Math.min(chunk.fromB, merge.b.state.doc.length)).number;
    const last = merge.b.state.doc.lineAt(Math.min(chunk.endB, merge.b.state.doc.length)).number;
    const lines = first === last ? "line " + first : "lines " + first + "–" + last;
    find("position").textContent = (index + 1) + " / " + count + " · " + lines;
    for (const [view, pos] of [[merge.a, chunk.fromA], [merge.b, chunk.fromB]]) {
      const anchor = Math.min(pos, view.state.doc.length);
      view.dispatch({ selection: { anchor }, effects: EditorView.scrollIntoView(anchor, { y: "center" }) });
    }
    if (!diskReview) find("restore").textContent = "Restore change " + (index + 1) + " in editor";
  }
  find("prev").disabled = find("next").disabled = count < 2;
  find("restore").disabled = !diskReview && !count;
  let approved = false;
  find("prev").onclick = () => move(-1);
  find("next").onclick = () => move(1);
  find("close").onclick = () => dialog.close();
  find("restore").onclick = () => {
    if (diskReview) {
      approved = true;
      dialog.close();
      return;
    }
    if (restore && restore(merge.a.state.doc, merge.chunks[index])) dialog.close();
    else find("position").textContent = "Source changed. Reopen comparison.";
  };
  dialog.onclose = () => {
    if (dialog.open) return;
    active = false;
    merge.destroy();
    host.replaceChildren();
    for (const id of ["prev", "next", "restore", "close"]) find(id).onclick = null;
    dialog.onclose = null;
    diskReview?.resolve(approved);
  };
  if (!source && (!framework || path.endsWith(".py"))) {
    for (const view of [merge.a, merge.b]) {
      void highlightPreview(view, target, () => active).catch(() => {});
    }
  }
  move(0);
}
