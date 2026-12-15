import { setLabel, translate as uiText } from "./i18n.js";
import { EditorState } from "@codemirror/state";
import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import { EditorView, lineNumbers, highlightActiveLine } from "@codemirror/view";
import { codeColors, highlightPreview, previewLanguage, previewTarget, previewNavigation } from "./preview-language.js";
import { editorAccess } from "./uc-language.js";
import { previewEdit } from "./live-preview.js";
import { recoveryContentHash } from "./source-document.js";

export function destinationFile(outputs, target, destination) {
  if (!Number.isSafeInteger(destination?.line) || destination.line < 1) return null;
  const file = targetFiles(outputs, target).find(item => item.path === destination.path);
  return file && recoveryContentHash(file.contents) === destination.hash ? file : null;
}

export function revealLine(view, number) {
  if (!Number.isSafeInteger(number) || number < 1 || number > view.state.doc.lines) return false;
  const row = view.state.doc.line(number);
  const anchor = row.from + Math.max(0, row.text.search(/\S/));
  view.dispatch({ selection: {anchor}, effects: EditorView.scrollIntoView(anchor, {y:"center"}) });
  view.focus();
  return true;
}

export function targetFiles(outputs, target) {
  return outputs.filter(file => file.symbol !== "generated-file-manifest" && previewTarget(file, target) === target);
}

export function sourceLocation(state, path) {
  const head = state.selection.main.head;
  // Use any work already done by the background parser. Bound synchronous
  // catch-up and retry when CodeMirror publishes the next tree.
  const tree = ensureSyntaxTree(state, Math.min(state.doc.length, head + 1), 2) ?? syntaxTree(state);
  for (let node = tree.resolveInner(head, 1); node; node = node.parent) {
    if (node.name !== "Function") continue;
    const name = node.getChild("Identifier");
    const target = node.getChild("TargetDirective")?.getChild("Identifier");
    return {
      path,
      name: name && state.sliceDoc(name.from, name.to),
      target: target && state.sliceDoc(target.from, target.to),
    };
  }
  return { path };
}

export function preferredFile(files, path, location) {
  const local = location
    ? files.filter(file => file.source === location.path && file.symbol?.startsWith("fn:")
      && (!location.target || location.target === previewTarget(file)))
    : [];
  return files.find(file => file.path === path)
    ?? (location?.name ? local.find(file => file.symbol.startsWith("fn:" + location.name + ":")) : undefined)
    ?? local.find(file => file.symbol.startsWith("fn:main:"))
    ?? local[0]
    ?? files.find(file => file.symbol?.startsWith("fn:main:"))
    ?? files.find(file => file.symbol?.startsWith("fn:"))
    ?? files[0];
}

// Keep the edited line visible even when the generated runtime fills several screens.
export function previewChange(state, before, after) {
  const changes = previewEdit(before, after);
  const anchor = state.doc.lineAt(changes.from).from;
  return {
    changes,
    selection: { anchor },
    effects: EditorView.scrollIntoView(anchor, { y: "center" }),
  };
}

export function createSidePreview(panel, picker, status, host, jump) {
  let view, current, previous, files = [];
  let selectedTarget, location;
  const choices = new Map();
  function clear() {
    view?.destroy();
    view = current = previous = undefined;
  }
  function display(file) {
    if (!file) {
      clear();
      return;
    }
    const text = (file.contents ?? "").replaceAll("\r\n", "\n");
    if (current !== file.path) {
      clear();
      current = file.path;
      previous = text;
      const instance = view = new EditorView({
        parent: host,
        state: EditorState.create({
          doc: text,
          extensions: [
            editorAccess(false), previewLanguage, previewNavigation(jump, file.path), lineNumbers(), highlightActiveLine(),
            EditorView.lineWrapping,
            EditorView.contentAttributes.of({ "aria-label": "Read-only generated code", tabindex: "0" }),
            EditorView.theme({
              "&": { height: "100%", color: "var(--ui-text, #dce4e2)", backgroundColor: "var(--ui-panel, #151a1c)" },
              ".cm-content": { fontFamily: "var(--mono)", fontSize: "12px", lineHeight: "1.7" },
              ".cm-gutters": { backgroundColor: "var(--ui-panel, #151a1c)", color: "var(--ui-muted, #687672)", border: "none" },
              ".cm-activeLine": { backgroundColor: "var(--ui-selected, #263c31)" },
            }, { dark: true }),
          ],
        }),
      });
      void highlightPreview(instance, previewTarget(file), () => instance === view)
        .catch(() => { if (view === instance) setLabel(status, "Plain text"); });
      const main = text.search(/^(?:def |function |fn )(?:_uc_fn_\w+_)?main\(/m);
      if (main > 0) instance.dispatch({ effects: EditorView.scrollIntoView(main, { y: "center" }) });
      return;
    }
    if (previous === text) return;
    view.dispatch(previewChange(view.state, previous, text));
    previous = text;
  }
  function selectFile(requested) {
    const pinned = choices.get(selectedTarget);
    const file = requested ?? preferredFile(files, pinned, location);
    if (file) {
      const auto = files.length > 1 && file.path !== pinned;
      if (auto) picker.options[0].text = "Auto · " + file.path;
      picker.value = auto ? "" : file.path;
      picker.title = file.path;
    } else picker.title = "";
    display(file);
  }
  picker.onchange = () => {
    if (picker.value) choices.set(selectedTarget, picker.value);
    else choices.delete(selectedTarget);
    selectFile();
  };
  return {
    hasCode() {
      return Boolean(view?.state.doc.length);
    },
    reveal(path, line) {
      const file = files.find(item => item.path === path);
      const pinned = choices.get(selectedTarget);
      if (panel.hidden || !file || (pinned && pinned !== path)) return false;
      selectFile(file);
      return revealLine(view, line);
    },
    hide() {
      panel.hidden = true;
      if (files.length) picker.replaceChildren();
      files = [];
      clear();
    },
    reset() {
      this.hide();
      choices.clear();
    },
    pending() {
      if (!panel.hidden && status.textContent !== uiText("Updating…")) setLabel(status, "Updating…");
    },
    follow(next) {
      if (panel.hidden || files.length < 2) return;
      if (location?.path === next.path && location.name === next.name && location.target === next.target) return;
      location = next;
      if (!choices.has(selectedTarget)) selectFile();
    },
    show(outputs, target, label, cursor) {
      panel.hidden = false;
      location = cursor;
      selectedTarget = target;
      const next = targetFiles(outputs, target);
      if (next.length !== files.length || next.some((file, i) => file.path !== files[i].path)) {
        const options = next.map(file => new Option(file.path, file.path));
        if (next.length > 1) options.unshift(new Option("Auto", ""));
        picker.replaceChildren(...options);
      }
      files = next;
      if (!files.some(file => file.path === choices.get(target))) choices.delete(target);
      picker.disabled = files.length < 2;
      setLabel(status, label || (files.length ? "Saved" : "No preview available"));
      selectFile();
    },
  };
}
