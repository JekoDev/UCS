import {StateEffect} from "@codemirror/state";
import {invertedEffects} from "@codemirror/commands";

// Keep secondary buffers attached to the initiating tab's undo/redo history.
export const relatedEdits = StateEffect.define();
export const relatedHistory = invertedEffects.of(transaction => transaction.effects
  .filter(effect => effect.is(relatedEdits))
  .map(effect => relatedEdits.of(effect.value.map(({entry,before,after}) =>
    ({entry,before:after,after:before})))));

function currentEntry(documents, entry) {
  const current = documents.get(entry.key);
  return current === entry || (entry.historyId && current?.historyId === entry.historyId) ? current : null;
}

export function applyRelated(documents, edits) {
  const targets = edits.map(({entry,before,after}) => ({entry:currentEntry(documents,entry),before,after}));
  if (targets.some(({entry,before}) => !entry ||
      entry.diskStatus || entry.text !== before)) return false;
  for (const {entry,after} of targets) {
    entry.text = after;
    entry.dirty = after !== entry.savedText;
    documents.set(entry.key,entry);
  }
  return true;
}

// Check the complete transaction before CodeMirror advances the active history.
// Undo commands bypass state filters, so this check runs in dispatchTransactions.
export function relatedConflict(documents, active, transactions) {
  let pending;
  for (const tr of transactions) for (const effect of tr.effects) {
    if (!effect.is(relatedEdits)) continue;
    if (documents.get(active.key) !== active || active.diskStatus) return active.path;
    pending ??= new Map();
    for (const {entry,before,after} of effect.value) {
      const current = currentEntry(documents, entry);
      if (!current || current.diskStatus ||
          (pending.get(current) ?? current.text) !== before) return entry.path;
      pending.set(current, after);
    }
  }
  return null;
}

// LSP positions count UTF-16 units. Work on editor text for the active tab
// and on the original line endings for other files, in one forward scan.
export function renamePlan(text, edits, oldName, newName) {
  const invalid = () => { throw Error("The rename no longer matches the source. Start the rename again."); };
  if (!edits.length || !oldName || !newName || edits.some(e => !e?.range?.start || !e.range.end)) invalid();
  const ordered = [...edits].sort((a,b) => a.range.start.line - b.range.start.line ||
    a.range.start.character - b.range.start.character);
  const changes = [], parts = [];
  let line = 0, offset = 0, previous = 0;
  for (const {range:{start,end},newText} of ordered) {
    if (!Number.isInteger(start.line) || start.line < line || end.line !== start.line ||
        !Number.isInteger(start.character) || start.character < 0 ||
        end.character !== start.character + oldName.length || newText !== newName) invalid();
    while (line < start.line) {
      const newline = text.indexOf("\n", offset);
      if (newline < 0) invalid();
      offset = newline + 1;
      line++;
    }
    const from = offset + start.character, to = offset + end.character;
    if (from < previous || text.slice(from, to) !== oldName ||
        text.slice(Math.max(previous, offset), from).includes("\n")) invalid();
    parts.push(text.slice(previous, from), newName);
    changes.push({from,to,insert:newName});
    previous = to;
  }
  parts.push(text.slice(previous));
  return {changes, after:parts.join("")};
}
