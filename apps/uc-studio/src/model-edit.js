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
  let busy = false;
  function preview() {
    const model = selected();
    get("new").hidden = !!model;
    path.disabled = !!model;
    if (model) path.value = model.path;
    get("note").textContent = "Checks all project targets. " + (auto ?
      "Auto Generate is on and may save the change and regenerate outputs." :
      "Inserts an editor draft. Use Undo to revert.");
    get("error").textContent = "";
    try {
      get("preview").textContent = code();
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
      await apply(path.value, selected(), code());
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
