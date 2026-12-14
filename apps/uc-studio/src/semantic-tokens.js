import { StateEffect, StateField } from "@codemirror/state";
import { Decoration, ViewPlugin } from "@codemirror/view";

export const showSymbols = StateEffect.define();
const empty = [];
const kinds = ["function", "parameter", "variable"];
const marks = new Map();

// Keep absolute line and UTF-16 column in the first two slots for viewport lookup.
export function decodeSymbols(data) {
  if (!Array.isArray(data) || data.length % 5) return empty;
  const tokens = new Uint32Array(data.length);
  let line = 0, column = 0, end = 0;
  for (let i = 0; i < data.length; i += 5) {
    for (let j = i; j < i + 5; j++) {
      if (!Number.isSafeInteger(data[j]) || data[j] < 0 || data[j] > 0x7fffffff) return empty;
    }
    line += data[i];
    column = (data[i] ? 0 : column) + data[i+1];
    if ((!data[i] && column < end) || !data[i+2] || !kinds[data[i+3]] || data[i+4] > 15) return empty;
    end = column + data[i+2];
    if (line > 0x7fffffff || end > 0x7fffffff) return empty;
    tokens[i] = line;
    tokens[i+1] = column;
    tokens[i+2] = data[i+2];
    tokens[i+3] = data[i+3];
    tokens[i+4] = data[i+4];
  }
  return tokens;
}

export const symbolField = StateField.define({
  create: () => empty,
  update(value, transaction) {
    if (transaction.docChanged) return empty;
    for (const effect of transaction.effects) if (effect.is(showSymbols)) return decodeSymbols(effect.value);
    return value;
  },
});

export function visibleSymbols({state, visibleRanges}) {
  const tokens = state.field(symbolField);
  const ranges = [];
  let last = -1;
  for (const {from, to} of visibleRanges) {
    const first = state.doc.lineAt(from);
    let lo = 0, hi = tokens.length / 5;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1, i = mid * 5;
      if (tokens[i] < first.number - 1 ||
          (tokens[i] === first.number - 1 && tokens[i+1] + tokens[i+2] <= from - first.from)) lo = mid + 1;
      else hi = mid;
    }
    let row = first;
    for (let i = lo * 5; i < tokens.length; i += 5) {
      if (tokens[i] >= state.doc.lines) break;
      if (row.number !== tokens[i] + 1) row = state.doc.line(tokens[i] + 1);
      const start = row.from + tokens[i+1], end = start + tokens[i+2];
      if (start >= to) break;
      if (start <= last || end > row.to) continue;
      const kind = tokens[i+3], flags = tokens[i+4], key = kind * 16 + flags;
      if (!marks.has(key)) {
        const classes = ["uc-symbol", "uc-" + kinds[kind]];
        if (flags & 1) classes.push("uc-declaration");
        if (flags & 2) classes.push("uc-readonly");
        if (flags & 4) classes.push("uc-write");
        if (flags & 8) classes.push("uc-builtin");
        marks.set(key, Decoration.mark({class: classes.join(" ")}));
      }
      ranges.push(marks.get(key).range(start, end));
      last = start;
    }
  }
  return Decoration.set(ranges);
}

export const semanticHighlighting = [symbolField, ViewPlugin.fromClass(class {
  constructor(view) { this.decorations = visibleSymbols(view); }
  update(update) {
    if (update.viewportChanged || update.state.field(symbolField) !== update.startState.field(symbolField)) {
      this.decorations = visibleSymbols(update.view);
    }
  }
}, { decorations: plugin => plugin.decorations })];
