import { isolateHistory } from "@codemirror/commands";

export function lspOffset(state, position) {
  if (!Number.isInteger(position?.line) || !Number.isInteger(position?.character)) return null;
  if (position.line < 0 || position.line >= state.doc.lines || position.character < 0) return null;
  const line = state.doc.line(position.line + 1);
  if (position.character > line.length) return null;
  return line.from + position.character;
}

const punctuation = new Set([";", ")", "]", "}", ":", ">"]);

export function prepareFix(state, action) {
  const edit = action?.edit;
  if (state.readOnly || !punctuation.has(edit?.newText)) return null;
  const from = lspOffset(state, edit.range?.start);
  if (from === null || from !== lspOffset(state, edit.range?.end)) return null;
  const line = state.doc.lineAt(from);
  const insert = edit.newText;
  return {
    title: "Insert '" + insert + "' on line " + line.number,
    before: state.sliceDoc(Math.max(line.from, from - 80), from),
    after: state.sliceDoc(from, Math.min(line.to, from + 80)),
    insert,
    apply(view) {
      if (view.state.readOnly || view.state.doc !== state.doc) return false;
      view.dispatch({
        changes: {from, insert},
        selection: {anchor: from + 1},
        annotations: isolateHistory.of("full"),
        userEvent: "input.quickfix",
        scrollIntoView: true,
      });
      return true;
    },
  };
}
