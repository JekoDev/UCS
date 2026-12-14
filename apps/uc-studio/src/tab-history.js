import { historyField, isolateHistory } from "@codemirror/commands";
import { foldState } from "@codemirror/language";

// Keep only immutable editor data. A full EditorState retains listeners,
// language services and DOM references belonging to the destroyed view.
const sessions = new WeakMap();

export function bindSourceView(view, source) {
  sessions.set(view, source.editorSession);
}

export function rememberSourceView(view) {
  const session = sessions.get(view);
  if (!session) return;
  const {state} = view;
  const isolated = state.update({annotations:isolateHistory.of("after")}).state;
  session.snapshot = {
    doc:state.doc,
    selection:state.selection,
    scrollTo:view.scrollSnapshot(),
    folds:state.field(foldState, false),
    history:isolated.field(historyField),
  };
  sessions.delete(view);
}

export function resumeSource(source) {
  const saved = source.editorSession.snapshot;
  if (!saved) return {doc:source.text, extension:[]};
  delete source.editorSession.snapshot;
  const {doc, selection, scrollTo, history, folds} = saved;
  const extension = [historyField.init(() => history)];
  if (folds?.size) extension.push(foldState.init(() => folds));
  return {doc, selection, scrollTo, extension};
}
