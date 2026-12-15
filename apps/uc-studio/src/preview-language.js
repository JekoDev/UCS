import { Compartment } from "@codemirror/state";
import { HighlightStyle, syntaxHighlighting, ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import { EditorView, keymap } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";

const previewSyntax = new Compartment();
export const previewLanguage = previewSyntax.of([]);

const nameNodes = new Set(["VariableName", "VariableDefinition", "Identifier", "BoundIdentifier", "PropertyName", "PropertyDefinition"]);

export function generatedIdentifier(state, pos) {
  const tree = ensureSyntaxTree(state, Math.min(pos + 1, state.doc.length), 25) ?? syntaxTree(state);
  for (const bias of [1, -1]) {
    const node = tree.resolveInner(pos, bias);
    if (!nameNodes.has(node.name)) continue;
    const token = state.sliceDoc(node.from, node.to);
    if (/^_uc_(?:fn|local)_[0-9a-f]{16}_[A-Za-z][A-Za-z0-9_]*$/.test(token)) return token;
  }
  return null;
}

export function previewDestination(state, path, pos, statementOnly = false) {
  const identifier = statementOnly ? null : generatedIdentifier(state, pos);
  return identifier ? { identifier } : { path, line: state.doc.lineAt(pos).number };
}

export function previewNavigation(jump, path) {
  const navigate = statementOnly => view => {
    jump(view, previewDestination(view.state, path, view.state.selection.main.head, statementOnly));
    return true;
  };
  return [
    EditorView.contentAttributes.of({tabindex: "0", title: "F12 opens the UC declaration or statement. Shift+F12 always opens the statement."}),
    keymap.of([{key: "F12", run: navigate(false)}, {key: "Shift-F12", run: navigate(true)}]),
    EditorView.domEventHandlers({
      mousedown(event, view) {
        if (event.button !== 0 || !(event.ctrlKey || event.metaKey)) return false;
        const pos = view.posAtCoords({x: event.clientX, y: event.clientY});
        if (pos == null) return false;
        const destination = previewDestination(view.state, path, pos, event.shiftKey);
        if (!destination.identifier && !event.shiftKey) return false;
        event.preventDefault();
        jump(view, destination);
        return true;
      },
    }),
  ];
}

export function previewTarget(output, fallback) {
  if (output.target) return output.target;
  const suffix = output.path.split(".").pop().toLowerCase();
  switch (suffix) {
    case "py": return "python";
    case "js": case "cjs": case "mjs": return "javascript";
    case "rs": return "rust";
    default: return fallback;
  }
}

export const codeColors = syntaxHighlighting(HighlightStyle.define([
  { tag: t.keyword, color: "var(--ui-purple, #d5b6f3)" },
  { tag: [t.string, t.regexp], color: "var(--ui-accent, #bddfa4)" },
  { tag: [t.number, t.bool, t.null], color: "var(--ui-warning, #f2c487)" },
  { tag: t.comment, color: "var(--ui-muted, #99aca3)", fontStyle: "italic" },
  { tag: [t.function(t.variableName), t.function(t.propertyName)], color: "var(--ui-blue, #94d5e8)" },
  { tag: [t.typeName, t.className], color: "var(--ui-teal, #88dbc3)" },
  { tag: t.operator, color: "var(--ui-error, #e9bec4)" },
]));

export async function highlightPreview(view, target, isCurrent) {
  let language;
  switch (target) {
    case "python": language = (await import("@codemirror/lang-python")).pythonLanguage; break;
    case "javascript": language = (await import("@codemirror/lang-javascript")).javascriptLanguage; break;
    case "rust": language = (await import("@codemirror/lang-rust")).rustLanguage; break;
    default: return;
  }
  if (isCurrent()) view.dispatch({ effects: previewSyntax.reconfigure([language, codeColors]) });
}
