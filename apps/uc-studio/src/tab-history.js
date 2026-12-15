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

// Only keep clean tabs from this workspace. Paths are cheap, but a CodeMirror
// snapshot also keeps a document tree and its undo history alive.
export class ClosedTabs {
  #items = new Map();

  clear() { this.#items.clear(); }
  forget(key) { this.#items.delete(key); }

  remember(entry) {
    this.forget(entry.key);
    if (entry.dirty || entry.diskStatus || entry.unavailable || entry.recovered) return;
    const {key, kind, path} = entry;
    const item = {key, kind, path};
    if (kind === "source" && entry.text === entry.savedText) {
      item.history = {text:entry.savedText, id:entry.historyId, snapshot:entry.editorSession.snapshot};
    }
    this.#items.set(key, item);
    if (this.#items.size > 10) this.forget(this.#items.keys().next().value);
    let remaining = 8 * 1024 * 1024;
    for (const tab of [...this.#items.values()].reverse()) {
      if (!tab.history) continue;
      if (tab.history.text.length > remaining) delete tab.history;
      else remaining -= tab.history.text.length;
    }
  }

  next(files, outputs) {
    for (const item of [...this.#items.values()].reverse()) {
      if (item.kind === "source" ? files.includes(item.path) : outputs.some(o => o.path === item.path))
        return {key:item.key, kind:item.kind, path:item.path};
    }
    return null;
  }

  restore(source) {
    const saved = this.#items.get(source.key)?.history;
    this.forget(source.key);
    if (saved && source.savedText === saved.text && !source.dirty && !source.diskStatus) {
      // Keep a fresh document object for in-flight reads and file watchers.
      source.historyId = saved.id;
      source.editorSession.snapshot = saved.snapshot;
    }
    return source;
  }
}
