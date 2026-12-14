import { snippetCompletion } from "@codemirror/autocomplete";
import { syntaxTree } from "@codemirror/language";

const controls = new Map([["ForStmt", "for"], ["IfStmt", "if"], ["WhileStmt", "while"]]);

// A file read may finish after another tab has already won focus.
export function sourceNavigation() {
  let pending;
  let lastSource;
  return {
    beginRead() {
      const request = pending = Symbol();
      return () => pending === request;
    },
    activate(entry) {
      pending = undefined;
      if (entry?.kind === "source") lastSource = entry.key;
    },
    reset() {
      pending = lastSource = undefined;
    },
    destination(files, documents, output) {
      const previous = documents.get(lastSource);
      if (previous?.kind === "source" && files.includes(previous.path)) return previous.path;
      if (output?.source && files.includes(output.source)) return output.source;
      const available = new Set(files);
      for (const entry of documents.values()) {
        if (entry.kind === "source" && available.has(entry.path)) return entry.path;
      }
      return files[0];
    },
  };
}

export function sourceTrail(state) {
  const head = state.selection.main.head;
  const trail = [];
  for (let node = syntaxTree(state).resolveInner(head, 1); node; node = node.parent) {
    if (node.name === "Function") {
      const name = node.getChild("Identifier");
      if (name) trail.push({ label: state.sliceDoc(name.from, name.to) + "()", pos: name.from });
    } else if (controls.has(node.name)) {
      trail.push({ label: controls.get(node.name), pos: node.from });
    }
  }
  return trail.reverse();
}

export function breadcrumbRenderer(container, path, view, source) {
  const file = document.createElement("button");
  file.type = "button";
  file.textContent = path.replaceAll("\\", "/").split("/").join(" › ");
  file.title = "Go to start of " + path;
  function jump(anchor) {
    view.dispatch({ selection: { anchor }, scrollIntoView: true });
    view.focus();
  }
  file.onclick = () => jump(0);
  container.replaceChildren(file);
  let previous = [];
  return () => {
    if (!source || container.firstChild !== file) return;
    const trail = sourceTrail(view.state);
    if (previous.length === trail.length && trail.every(({label, pos}, i) =>
      previous[i].label === label && previous[i].pos === pos)) return;
    previous = trail;
    container.replaceChildren(file);
    for (const {label, pos} of trail) {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = label;
      button.title = "Go to " + label;
      button.onclick = () => jump(pos);
      container.append(" › ", button);
    }
  };
}

function template(label, text) {
  return snippetCompletion(text, { label, type: "snippet", detail: "UC snippet" });
}

const declarations = [
  template("fn main", "fn main() {\n\t${0}\n}"),
  template("fn function", "fn ${1:name}(${2:value}: ${3:Int}) -> ${3:Int} {\n\treturn ${2:value};\n}${0}"),
];
const statements = [
  template("let binding", "let ${1:name} = ${2:0};${0}"),
  template("var binding", "var ${1:name} = ${2:0};${0}"),
  template("if block", "if (${1:true}) {\n\t${0}\n}"),
  template("if else", "if (${1:true}) {\n\t${2}\n} else {\n\t${0}\n}"),
  template("while loop", "while (${1:false}) {\n\t${0}\n}"),
  template("for in", "for ${1:item} in ${2:items} {\n\t${0}\n}"),
  template("print value", "print(${1:\"Hello\"});${0}"),
];

export function sourceSnippets(context) {
  const { state, pos, explicit } = context;
  if (state.readOnly || state.selection.ranges.length !== 1 || !state.selection.main.empty) return null;
  const word = context.matchBefore(/[a-zA-Z_]*/);
  if (!word || (!explicit && word.from === pos)) return null;
  const line = state.doc.lineAt(pos);
  if (state.sliceDoc(line.from, word.from).trim()) return null;
  for (let node = syntaxTree(state).resolveInner(word.from, -1); node; node = node.parent) {
    if (["LineComment", "BlockComment", "StringLiteral", "CallExpression", "ArrayLiteral", "Parameters"].includes(node.name)) return null;
    if (node.name === "Block") {
      const close = node.getChild("RBrace");
      if (!close || word.from <= close.from) return { from: word.from, options: statements };
    }
  }
  return { from: word.from, options: declarations };
}
