import { StateEffect, StateField } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";

class TypeLabel extends WidgetType {
  constructor(type) { super(); this.type = type; }
  eq(other) { return this.type === other.type; }
  toDOM() {
    const span = document.createElement("span");
    span.className = "uc-type-hint";
    span.textContent = ": " + this.type;
    span.title = "Inferred UC type";
    return span;
  }
}

export const showTypes = StateEffect.define();
export const typeHints = StateField.define({
  create: () => Decoration.none,
  update(value, transaction) {
    if (transaction.docChanged) return Decoration.none;
    for (const effect of transaction.effects) {
      if (!effect.is(showTypes)) continue;
      const ranges = [];
      const doc = transaction.newDoc;
      for (const { line, character, type } of effect.value) {
        if (!Number.isInteger(line) || line < 0 || line >= doc.lines) continue;
        const row = doc.line(line + 1);
        if (!Number.isInteger(character) || character < 1 || character > row.length) continue;
        ranges.push(Decoration.widget({ widget: new TypeLabel(type), side: 1 }).range(row.from + character));
      }
      return Decoration.set(ranges, true);
    }
    return value;
  },
  provide: field => EditorView.decorations.from(field),
});
