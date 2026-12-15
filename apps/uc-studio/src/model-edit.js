import {StateEffect} from "@codemirror/state";
import {invertedEffects} from "@codemirror/commands";

// Keep secondary buffers attached to the declaration's undo/redo history.
export const relatedEdits = StateEffect.define();
export const relatedHistory = invertedEffects.of(transaction => transaction.effects
  .filter(effect => effect.is(relatedEdits))
  .map(effect => relatedEdits.of(effect.value.map(({entry,before,after}) =>
    ({entry,before:after,after:before})))));

export function applyRelated(documents, edits) {
  if (edits.some(({entry,before}) => documents.get(entry.key) !== entry ||
      entry.diskStatus || entry.text !== before)) return false;
  for (const {entry,after} of edits) {
    entry.text = after;
    entry.dirty = after !== entry.savedText;
    documents.set(entry.key,entry);
  }
  return true;
}

export function initialValue(models, type, many, raw) {
  let parsed;
  try { parsed = JSON.parse(raw); }
  catch { throw Error('Enter JSON, for example 0, true, "text" or [].'); }
  function literal(kind, value) {
    if (kind.startsWith("Array<") && Array.isArray(value)) {
      return "[" + value.map(item => literal(kind.slice(6,-1),item)).join(", ") + "]";
    }
    if (kind === "String" && typeof value === "string") {
      if (/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/.test(value)) throw Error("Unsupported control character.");
      return JSON.stringify(value);
    }
    if (kind === "Bool" && typeof value === "boolean") return String(value);
    if (kind === "Int" && (Number.isSafeInteger(value) ||
        (typeof value === "string" && /^-?(0|[1-9]\d{0,18})$/.test(value)))) {
      const n = BigInt(value);
      if (BigInt.asIntN(64,n) === n) return n.toString();
    }
    if (kind === "Float" && Number.isFinite(value)) {
      const text = Object.is(value,-0) ? "-0" : String(value);
      return /[.eE]/.test(text) ? text : text+".0";
    }
    const model = models.find(m => m.name === kind);
    if (model && value && typeof value === "object" && !Array.isArray(value) &&
        Object.keys(value).length === model.fields.length && model.fields.every(f => Object.hasOwn(value,f.name))) {
      return kind+"("+model.fields.map(f => literal(f.type, value[f.name])).join(", ")+")";
    }
    throw Error("Expected "+kind+"."+ (kind === "Int" ? " Quote large integers to preserve all digits." : ""));
  }
  return literal(many ? "Array<"+type+">" : type, parsed);
}

// Convert scalar columns to editor offsets in one pass, including calls on the same line.
export function constructorEdits(source, sites, value) {
  if (!sites.length) return [];
  let pos = 0, line = 1, column = 1;
  return [...sites].sort((a,b) => a.line-b.line || a.column-b.column).map(site => {
    while (pos < source.length && (line < site.line || line === site.line && column < site.column)) {
      const ch = source.codePointAt(pos);
      pos += ch > 65535 ? 2 : 1;
      if (ch === 13 || ch === 10) {
        if (ch === 13 && source[pos] === "\n") pos++;
        line++;
        column = 1;
      } else column++;
    }
    if (source[pos] !== ")" || line !== site.line || column !== site.column) {
      throw Error("A constructor changed. Refresh the diagram.");
    }
    return {from:pos, insert:", "+value};
  });
}

const identifier = /^[A-Za-z_][A-Za-z_0-9]*$/;

export function declaration(models, owner, name, field, type, many) {
  const valid = value => identifier.test(value) && value.trim() === value;
  if (!owner && !valid(name)) throw Error("Enter a UC model name.");
  if (!valid(field)) throw Error("Enter a UC field name.");
  if (!owner && models.some(m => m.name === name)) throw Error("This model already exists.");
  if (owner?.fields.some(f => f.name === field)) throw Error("This field already exists.");
  if (!["String","Int","Float","Bool"].includes(type) && !models.some(m => m.name === type)) {
    throw Error("Choose a field type.");
  }
  const line = field + ": " + (many ? "Array<"+type+">" : type);
  return owner ? line : "model "+name+" {\n    "+line+"\n}";
}

// The UC lexer counts Unicode scalar values. CodeMirror offsets count UTF-16 units.
export function modelInsertion(doc, owner, code) {
  if (!owner) {
    const gap = !doc.length ? "" : doc.line(doc.lines).text ? "\n\n" : "\n";
    return {from:doc.length, insert:gap+code+"\n"};
  }
  const line = doc.line(owner.closeLine);
  const before = Array.from(line.text).slice(0, owner.closeColumn-1).join("");
  if (line.text[before.length] !== "}") throw Error("Model changed. Refresh the diagram.");
  const indent = doc.line(owner.line).text.match(/^[ \t]*/)[0];
  const fieldIndent = doc.line(owner.fields[0].line).text.match(/^[ \t]*/)[0];
  const pad = fieldIndent.length > indent.length ? fieldIndent : indent+"    ";
  const inline = before.trim().length > 0;
  return {from:inline ? line.from+before.length : line.from,
    insert:(inline ? "\n" : "") + pad+code+"\n"+(inline ? indent : "")};
}

export function modelDialog(graph, activePath, auto, apply) {
  const dialog = document.createElement("dialog");
  dialog.id = "model-dialog";
  dialog.className = "modal";
  dialog.setAttribute("aria-labelledby","model-heading");
  dialog.innerHTML = `<form autocomplete="off">
    <div class="modal-heading"><div><span class="eyebrow">DATA MODELS</span><h2 id="model-heading">Add a model or field</h2></div></div>
    <label class="field-label" for="model-owner">Destination</label>
    <select id="model-owner"><option value="">New model</option></select>
    <label class="field-label" for="model-path">UC source</label><select id="model-path"></select>
    <div id="model-new"><label class="field-label" for="model-name">Model name</label><input id="model-name" placeholder="Order"></div>
    <label class="field-label" for="model-field">Field name</label><input id="model-field" placeholder="items">
    <label class="field-label" for="model-type">Field type</label><select id="model-type"></select>
    <label class="target-choice"><input type="checkbox" id="model-many">Array of values</label>
    <div id="model-calls" hidden>
      <label class="target-choice"><input type="checkbox" id="model-update">Update existing constructor calls</label>
      <label class="field-label" for="model-initial">Initial value (JSON)</label>
      <input id="model-initial" placeholder='0, true, "text", [] or a model object'>
      <pre id="model-sites"></pre>
    </div>
    <pre id="model-preview"></pre>
    <p class="modal-note" id="model-note"></p>
    <p id="model-error" role="alert"></p>
    <div class="modal-actions"><button type="button" class="button" id="model-cancel">Cancel</button>
    <button class="button button-primary" id="model-apply">Validate and insert</button></div>
  </form>`;
  const get = id => dialog.querySelector("#model-"+id);
  const owner = get("owner"), path = get("path"), type = get("type"), submit = get("apply");
  const paths = Object.keys(graph.hashes).sort();
  for (const file of paths) path.add(new Option(file,file));
  if (paths.includes(activePath)) path.value = activePath;
  for (const model of graph.models) owner.add(new Option("Add field to "+model.name,model.name));
  for (const name of ["String","Int","Float","Bool",...graph.models.map(m => m.name)]) type.add(new Option(name,name));
  const selected = () => graph.models.find(m => m.name === owner.value);
  const code = () => declaration(graph.models, selected(), get("name").value, get("field").value, type.value, get("many").checked);
  const calls = () => graph.constructors.filter(site => site.model === selected()?.name);
  const initial = () => calls().length && get("update").checked ?
    initialValue(graph.models,type.value,get("many").checked,get("initial").value) : null;
  let busy = false;
  function preview() {
    const model = selected();
    const sites = calls();
    get("calls").hidden = !sites.length;
    get("initial").disabled = !get("update").checked;
    get("sites").textContent = sites.length+" call(s) across project targets\n"+sites.map(site =>
      site.path+":"+site.line+":"+site.column).join("\n");
    get("new").hidden = !!model;
    path.disabled = !!model;
    if (model) path.value = model.path;
    get("note").textContent = "Checks all project targets. " + (auto ?
      "Auto Generate is on and may save the change and regenerate outputs." :
      "Inserts an editor draft. Use Undo to revert.");
    get("error").textContent = "";
    try {
      const line = code();
      const value = initial();
      get("preview").textContent = line+(value === null ? "" : "\n"+model.name+"(…, "+value+")");
      submit.disabled = busy || !path.value;
    } catch (error) {
      get("preview").textContent = error.message;
      submit.disabled = true;
    }
  }
  dialog.oninput = preview;
  dialog.oncancel = event => { if (busy) event.preventDefault(); };
  dialog.onclose = () => dialog.remove();
  get("cancel").onclick = () => dialog.close();
  dialog.querySelector("form").onsubmit = async event => {
    event.preventDefault();
    if (busy || submit.disabled) return;
    busy = true;
    const controls = dialog.querySelectorAll("button,input,select");
    controls.forEach(control => control.disabled = true);
    get("error").textContent = "Checking project…";
    try {
      await apply(path.value, selected(), code(), calls(), initial());
      dialog.close();
    } catch (error) {
      busy = false;
      controls.forEach(control => control.disabled = false);
      preview();
      get("error").textContent = String(error.message ?? error);
    }
  };
  document.body.append(dialog);
  preview();
  dialog.showModal();
  get("name").focus();
}
