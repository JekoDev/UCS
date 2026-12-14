import { syntaxTree } from "@codemirror/language";
import { insideStringOrComment } from "./uc-language.js";
import { StateEffect, StateField } from "@codemirror/state";
import { ViewPlugin, keymap, showTooltip } from "@codemirror/view";

const setHint = StateEffect.define();
const clearHint = StateEffect.define();
const hint = StateField.define({
  create: () => null,
  update(value, tr) {
    if (tr.docChanged || tr.selection) return null;
    for (const effect of tr.effects) {
      if (effect.is(setHint)) return effect.value;
      if (effect.is(clearHint)) return null;
    }
    return value;
  },
  provide: field => showTooltip.from(field),
});

export function inCall(state) {
  const { head, empty } = state.selection.main;
  if (!empty || state.selection.ranges.length !== 1 || insideStringOrComment(state, head)) return false;
  for (let node = syntaxTree(state).resolveInner(head, -1); node; node = node.parent) {
    if (node.name !== "CallExpression") continue;
    const open = node.getChild("LParen");
    const close = node.getChild("RParen");
    if (open && open.to <= head && (!close || head <= close.from)) return true;
  }
  return false;
}

export function signatureParts(result) {
  const signature = result?.signatures?.[result.activeSignature ?? 0];
  if (!signature?.label) return null;
  const label = signature.label;
  const active = signature.parameters?.[result.activeParameter]?.label;
  if (!active) return [label, "", ""];
  const start = signature.parameters.slice(0, result.activeParameter)
    .reduce((offset, parameter) => offset + parameter.label.length + 2, label.indexOf("(") + 1);
  if (!label.startsWith(active, start)) return [label, "", ""];
  return [label.slice(0, start), active, label.slice(start + active.length)];
}

export function plainDocs(item) {
  const docs = item?.documentation;
  return docs?.kind === "plaintext" && typeof docs.value === "string" ? docs.value : undefined;
}

function tooltip(pos, [before, active, after], docs) {
  return {
    pos, above: true,
    create() {
      const dom = document.createElement("div");
      dom.className = "uc-hover-tooltip uc-signature";
      dom.setAttribute("role", "status");
      const parameter = document.createElement("strong");
      parameter.textContent = active;
      if (active) dom.append(before, parameter, after);
      else dom.textContent = before;
      if (docs) dom.append("\n\n" + docs);
      return { dom };
    },
  };
}

export function dismissSignature(view) {
  if (view?.state.field(hint, false) === undefined) return false;
  const visible = Boolean(view.state.field(hint));
  view.dispatch({ effects: clearHint.of(null) });
  return visible;
}

export function signatureHelp(request) {
  const plugin = ViewPlugin.fromClass(class {
    constructor(view) {
      this.view = view;
      this.sequence = 0;
    }
    cancel() {
      clearTimeout(this.timer);
      this.sequence++;
    }
    destroy() { this.cancel(); }
    update(update) {
      if (update.transactions.some(tr => tr.effects.some(e => e.is(clearHint)))) {
        this.cancel();
      } else if (update.docChanged || update.selectionSet) {
        this.cancel();
        this.timer = setTimeout(() => this.show(false), 220);
      }
    }
    async show(explicit) {
      this.cancel();
      const sequence = this.sequence;
      const view = this.view;
      if (!view.hasFocus || view.state.readOnly || (!explicit && !inCall(view.state))) return;
      const pos = view.state.selection.main.head;
      try {
        const result = await request(view, pos);
        const parts = signatureParts(result);
        const docs = plainDocs(result?.signatures?.[result.activeSignature ?? 0]);
        if (sequence !== this.sequence || !view.hasFocus || view.state.readOnly) return;
        view.dispatch({ effects: setHint.of(parts ? tooltip(pos, parts, docs) : null) });
      } catch {
        if (sequence === this.sequence) dismissSignature(view);
      }
    }
  });
  return [hint, plugin, keymap.of([
    { key: "Mod-Shift-Space", run(view) { void view.plugin(plugin).show(true); return true; } },
    { key: "Escape", run: dismissSignature },
  ])];
}
