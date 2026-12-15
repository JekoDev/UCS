export function describeFile(file) {
  const lines = [file.path, [file.language, file.status, file.reason].filter(Boolean).join(" · ")];
  if (file.schemaNote) lines.push("", file.schemaNote);
  if (file.functionNote) lines.push("", file.functionNote);
  if (file.packageName) lines.push("Package  " + file.packageName);
  if (file.declaredFrameworks?.length) lines.push("Declared frameworks  " + file.declaredFrameworks.join(", "));
  if (file.dependencies) {
    lines.push("", "Declared dependencies · " + file.dependencies.length);
    for (const dep of file.dependencies) {
      const extras = dep.extras?.length ? "[" + dep.extras.join(", ") + "]" : "";
      const constraint = dep.constraint && file.language === "npm" ? " " + dep.constraint : dep.constraint ?? "";
      const label = dep.name + extras + constraint;
      lines.push([label, dep.group, dep.conditional && "conditional", dep.directReference && "direct reference",
        dep.specOmitted && "specification omitted", dep.workspace && "workspace", dep.line && "L" + dep.line].filter(Boolean).join(" · "));
      if (dep.matchingManifest) lines.push("  Name match → " + dep.matchingManifest);
    }
    if (file.unparsedDependencies) lines.push("Review manually · " + file.unparsedDependencies + " entries");
    for (const note of file.dependencyNotes ?? []) lines.push("Review · " + note);
  }
  if (file.imports?.length) lines.push("", "Imports", ...file.imports);
  if (file.typeImports?.length) {
    lines.push("", "Type imports");
    for (const link of file.typeImports) {
      const binding = link.local === link.name ? link.name : link.name + " as " + link.local;
      lines.push("L" + link.line + " · " + binding + " → " + link.path + ":" + link.targetLine +
        (link.ucName ? " · UC model " + link.ucName : ""));
    }
  }
  for (const symbol of file.symbols ?? []) {
    lines.push("", symbol.kind+" "+symbol.name+" · L"+symbol.line);
    if (symbol.conversion) lines.push(symbol.conversion === "function-candidate" ? "UC function candidate" : "Native · "+symbol.conversion);
    if (symbol.ucName && symbol.ucName !== symbol.name) lines.push("UC name · " + symbol.ucName);
    for (const call of symbol.calls ?? []) {
      const binding = call.local && call.local !== call.name ? call.local + " → " : "";
      lines.push("L"+call.line+" → "+binding+call.name+" · "+call.path+":"+call.targetLine);
    }
    if (symbol.fields?.length) lines.push("Fields  "+symbol.fields.join(", "));
    if (symbol.methods?.length) lines.push("Methods  "+symbol.methods.join(", "));
  }
  for (const route of file.routeHints ?? []) {
    lines.push("", route.decorator+" "+route.path+" → "+route.handler+" · L"+route.line);
  }
  return lines.join("\n");
}

export function overview(report) {
  const files = report.files.filter(f => f.status !== "directory");
  const manifests = files.filter(file => file.dependencies);
  const npm = manifests.filter(file => file.language === "npm");
  const frameworks = [...new Set(npm.flatMap(file => file.declaredFrameworks ?? []))].sort();
  const declared = manifests.reduce((total, file) => total + file.dependencies.length, 0);
  const review = manifests.filter(file => file.unparsedDependencies || file.dependencyNotes?.length).length;
  const count = status => files.filter(f => f.status === status).length;
  return [
    count("schema-candidate")+" schema files · "+count("native")+" native · "+count("skipped")+" skipped",
    ...(files.some(file => file.wireVersion === 1)
      ? ["UC model declarations · original names and Int fields restored"] : []),
    ...(files.some(file => !file.wireVersion && file.schemaNote && file.language === "TypeScript")
      ? ["TypeScript models · immutable values · number → finite Float"] : []),
    ...(files.some(file => file.functionNote) ? ["TypeScript functions · plain data and finite numbers"] : []),
    "Function candidates  "+(report.functionCount ?? 0),
    "Framework hints  "+(report.frameworkHints.join(", ") || "none"),
    ...(manifests.length ? ["Dependency declarations  " + declared + " · manifests " + manifests.length +
      (review ? " · review " + review : "")] : []),
    ...(npm.length ? ["npm manifests  " + npm.length +
      (frameworks.length ? " · declared frameworks  " + frameworks.join(", ") : "")] : []),
    "Matching function groups  "+report.matchingFunctions.length,
    ...report.matchingFunctions.map(group => group.map(f => f.path+":"+f.line+" "+f.name).join("  ≈  ")),
    ...report.diagnostics.map(d => [d.target,d.code,d.line && "L"+d.line,d.message].filter(Boolean).join(" · ")),
  ].join("\n");
}

export async function importWizard({invoke, open, create}) {
  const dialog = document.createElement("dialog");
  dialog.className = "modal";
  dialog.id = "migration";
  dialog.innerHTML = `<form>
    <div class="modal-heading"><div><span class="eyebrow">IMPORT · PYTHON + TYPESCRIPT</span><h2>Review a native project</h2></div>
      <button type="button" class="close-button" id="mig-close" aria-label="Close import">×</button></div>
    <label class="field-label" for="mig-root">Existing project folder</label>
    <div class="mig-row"><input id="mig-root" placeholder="Absolute folder path" autocomplete="off">
      <button type="button" id="mig-source" class="button button-quiet">Browse…</button></div>
    <label class="field-label" for="mig-python">Trusted Python interpreter · from PATH</label>
    <select id="mig-python"></select>
    <p class="modal-note">Analyze runs the selected interpreter in isolated mode. It reads Python code, TypeScript models and typed functions and dependency files without running the project. Choose a trusted installation outside the source folder.</p>
    <div class="mig-row"><button type="button" class="button button-secondary" id="mig-scan" disabled>Analyze project</button>
      <span role="status" id="mig-status">Finding Python…</span></div>
    <section hidden id="mig-results">
      <pre id="mig-overview"></pre>
      <div class="mig-columns">
        <div><label class="field-label" for="mig-file">Source inventory</label>
          <select id="mig-file"></select><pre id="mig-details" tabindex="0"></pre></div>
        <div><label class="field-label" for="mig-mode">Checked UC draft</label>
          <select id="mig-mode"></select>
          <pre tabindex="0" id="mig-code"></pre></div>
      </div>
      <button type="button" class="button button-quiet" id="mig-copy">Copy JSON report</button>
      <div id="mig-destination" hidden>
        <p class="modal-note">Only the selected draft will be copied. Check 64-bit integer ranges and immutable list semantics. Native code and routes stay in the original folder.</p>
        <div class="mig-columns">
          <div><label class="field-label" for="mig-name">New project name</label><input id="mig-name" value="imported-project"></div>
          <div><label class="field-label" for="mig-target">Target</label><select id="mig-target">
            <option value="python">Python</option><option value="javascript">JavaScript</option><option value="rust">Rust</option></select></div>
        </div>
        <label class="field-label" for="mig-parent">Destination parent outside the original project</label>
        <div class="mig-row"><input id="mig-parent" placeholder="Absolute folder path" autocomplete="off">
          <button type="button" id="mig-browse" class="button button-quiet">Browse…</button></div>
        <div class="modal-actions"><button type="submit" class="button button-primary" id="mig-create">Create project from draft</button></div>
      </div>
    </section>
    <p id="mig-error" role="alert"></p>
  </form>`;
  document.body.append(dialog);
  const el = key => dialog.querySelector("#mig-"+key);
  let report = null, busy = false;
  function lock(value) {
    busy = value;
    for (const field of dialog.querySelectorAll("button,input,select")) field.disabled = value;
    el("scan").disabled = value || !el("python").value || !el("root").value.trim();
  }
  function reset() {
    report = null;
    el("results").hidden = true;
    el("status").textContent = "";
    el("error").textContent = "";
    lock(false);
  }
  function fail(error) {
    el("error").textContent = String(error);
    el("error").scrollIntoView({block:"nearest"});
  }
  async function browse(key) {
    try {
      const path = await open({directory:true,multiple:false});
      if (typeof path === "string") {
        el(key).value = path;
        if (key === "root") reset();
      }
    } catch (error) { fail(error); }
  }
  el("source").onclick = () => browse("root");
  el("browse").onclick = () => browse("parent");
  el("root").oninput = el("python").onchange = reset;
  el("close").onclick = () => dialog.close();
  dialog.oncancel = event => { if (busy) event.preventDefault(); };
  dialog.onclose = () => dialog.remove();
  el("copy").onclick = async () => {
    try {
      await navigator.clipboard.writeText(JSON.stringify(report,null,2));
      el("status").textContent = "Report copied.";
    } catch (error) { fail(error); }
  };
  el("scan").onclick = async () => {
    reset();
    lock(true);
    el("status").textContent = "Analyzing…";
    try {
      report = await invoke("inspect_native_project", {directory:el("root").value.trim(),python:el("python").value});
      el("overview").textContent = overview(report);
      const files = report.files.filter(f => f.status !== "directory");
      const list = el("file");
      list.replaceChildren(...files.map((f,i) => new Option(f.path+" · "+f.status,String(i))));
      list.onchange = () => {
        el("details").textContent = files.length ? describeFile(files[list.selectedIndex]) : "No files found.";
      };
      list.onchange();
      const mode = el("mode");
      mode.replaceChildren();
      if (report.models) mode.add(new Option("Models only · src/models.uc","models"));
      if (report.source && report.functionCount) {
        mode.add(new Option((report.models ? "Models + functions" : "Functions")+" · src/imported.uc","source"));
      }
      if (!mode.options.length) mode.add(new Option("No validated draft",""));
      mode.onchange = () => {
        el("code").textContent = report[mode.value] ?? "Review skipped files and diagnostics.";
      };
      mode.onchange();
      el("destination").hidden = !report.reviewId;
      el("results").hidden = false;
    } catch (error) { fail(error); }
    finally { lock(false); el("status").textContent = ""; }
  };
  dialog.querySelector("form").onsubmit = async event => {
    event.preventDefault();
    if (busy || !report?.reviewId) return;
    if (!el("parent").value.trim() || !el("name").value.trim()) return fail("Choose a destination and project name.");
    el("error").textContent = "";
    lock(true);
    try {
      if (await create({parent:el("parent").value.trim(),name:el("name").value.trim(),
        target:el("target").value,migrationId:report.reviewId,includeFunctions:el("mode").value === "source",
        additionalTargets:[],splitMode:"single",sourceRoot:"src",framework:null})) dialog.close();
    } catch (error) { fail(error); }
    finally { lock(false); }
  };
  dialog.showModal();
  try {
    const tools = await invoke("find_toolchains");
    const paths = tools.find(t => t.target === "python")?.paths ?? [];
    el("python").replaceChildren(...paths.map(p => new Option(p,p)));
    reset();
    if (!paths.length) fail("No Python found. Add a trusted Python installation to PATH and restart Studio.");
  } catch (error) { fail(error); }
}
