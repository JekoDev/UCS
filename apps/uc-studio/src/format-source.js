import { isolateHistory } from "@codemirror/commands";

export function applyFormatting(view, original, edits) {
  if (view.state.readOnly || view.state.doc !== original) return false;
  let end = 0;
  for (const { from, to, insert } of edits) {
    if (!Number.isInteger(from) || !Number.isInteger(to) || from < end || to < from ||
        to > original.length || typeof insert !== "string" || insert.trim() ||
        original.sliceString(from, to).trim()) {
      throw new Error("Invalid formatting edit. Document left unchanged.");
    }
    end = to;
  }
  if (edits.length) view.dispatch({
    changes: edits,
    annotations: isolateHistory.of("full"),
    userEvent: "input.format",
  });
  return true;
}
