import { graphBlob } from "../src/architecture.js";
import { EditorView } from "@codemirror/view";
import { foldCode, foldedRanges, ensureSyntaxTree } from "@codemirror/language";
import { undoDepth, undo, redo } from "@codemirror/commands";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { toolchainDialog } from "../src/toolchains.js";
import { recoveryContentHash } from "../src/source-document.js";

async function until(description, check) {
  const deadline = performance.now() + 10000;
  while (!check()) {
    if (performance.now() > deadline) {
      const state = {
        status:document.querySelector("#toolbar-status")?.textContent,
        disabled:document.querySelector("#build-project")?.disabled,
        split:!document.querySelector("#side-preview")?.hidden,
        modal:document.querySelector("dialog[open]")?.id,
        toast:document.querySelector("#toast")?.textContent?.slice(0,160),
      };
      throw new Error("Timeout: " + description + " " + JSON.stringify(state));
    }
    await new Promise(resolve => setTimeout(resolve, 40));
  }
}

// Measure an ordinary edit through WebView, validation and the split editor.
// Hidden WebViews may throttle animation frames, so observe the preview DOM.
async function timeSplit(view) {
  const panel = document.querySelector("#side-preview");
  const times = [];
  let rendered = 0;
  for (const suffix of "0123456789x") {
    const from = view().state.doc.toString().indexOf('");') - 1;
    const expected = '_uc_print("Hello from UC ' + suffix + '")';
    const duration = await new Promise((resolve, reject) => {
      const observer = new MutationObserver(() => {
        const content = panel.querySelector(".cm-content");
        if (!content || !EditorView.findFromDOM(content).state.doc.toString().includes(expected)) return;
        const elapsed = performance.now() - start;
        if (content.textContent.includes(expected)) rendered++;
        clearTimeout(timeout);
        observer.disconnect();
        resolve(elapsed);
      });
      observer.observe(panel, { childList: true, subtree: true, characterData: true });
      const timeout = setTimeout(() => {
        observer.disconnect();
        reject(new Error("Missing split update for " + suffix));
      }, 5000);
      const start = performance.now();
      view().dispatch({ changes: { from, to: from + 1, insert: suffix }, userEvent: "input.type" });
    });
    times.push(Math.round(duration));
  }
  const measured = times.slice(2).sort((a, b) => a - b);
  return "split-ms " + JSON.stringify({ times, median: measured[4], rendered });
}

async function checkSlowSplit(view, saved) {
  const before = await saved();
  const content = () => document.querySelector("#side-code .cm-content")?.textContent ?? "";
  const from = view().state.doc.toString().indexOf("Hello from UC x") + "Hello from UC ".length;
  const type = insert => view().dispatch({changes:{from, to:from+1, insert}, userEvent:"input.type"});
  const replies = [];
  window.holdPreviewReply = args => args.preview && new Promise(resolve => replies.push(resolve));
  try {
    type("a");
    await until("first delayed validation", () => replies.length === 1);
    type("b");
    replies[0]();
    await until("second delayed validation", () => replies.length === 2);
    await until("intermediate frame during validation", () => content().includes('_uc_print("Hello from UC a")'));
    if (document.querySelector("#side-state").textContent !== "Updating…" || await saved() !== before) {
      throw new Error("Intermediate preview was treated as current or saved");
    }
    replies[1]();
    await until("latest checked frame", () => content().includes('_uc_print("Hello from UC b")') &&
      document.querySelector("#side-state").textContent === "Live · unsaved");
  } finally {
    delete window.holdPreviewReply;
    replies.forEach(resolve => resolve());
  }
  type("x");
  await until("restored after delayed validation", () => content().includes('_uc_print("Hello from UC x")'));
}

async function checkContinuousTyping(view) {
  const content = () => document.querySelector("#side-code .cm-content")?.textContent ?? "";
  const prefix = 'Hello from UC ';
  const from = view().state.doc.toString().indexOf(prefix + 'x') + prefix.length;
  const edit = (value, length) => view().dispatch({
    changes: {from, to: from + length, insert: value}, userEvent: "input.type",
  });
  const seen = new Set();
  let length = 1;
  for (let i = 0; i < 36; i++) {
    const value = "burst" + i;
    edit(value, length);
    length = value.length;
    await new Promise(resolve => setTimeout(resolve, 45));
    const match = content().match(/_uc_print\("Hello from UC burst(\d+)"\)/);
    if (match && i < 35) seen.add(Number(match[1]));
  }
  await until("final burst edit", () => content().includes('_uc_print("Hello from UC burst35")'));
  if (!seen.size) throw new Error("Split stayed stale throughout continuous typing");
  edit("x", length);
  await until("restored split after burst", () => content().includes('_uc_print("Hello from UC x")'));
  return "burst-frames " + JSON.stringify([...seen]);
}

async function checkLongTab(view, click, report) {
  click('.source-item[title="src/scroll.uc"]');
  await until("long source", () => view().state.doc.lines > 1200 && !view().state.readOnly);
  const source = view();
  await until("foldable function", () => ensureSyntaxTree(source.state, 1300, 20));
  if (!foldCode(source) || foldedRanges(source.state).size !== 1) throw new Error("Missing UC fold");
  const anchor = source.state.doc.line(620).from;
  source.dispatch({selection:{anchor}, effects:EditorView.scrollIntoView(anchor, {y:"center"})});
  const visible = editor => editor.scrollDOM.scrollTop > 5000 && editor.contentDOM.textContent.includes("// row 537");
  await until("scrolled source", () => visible(source));
  // Leave the cursor away from the top edge to distinguish snapshot restoration
  // from CodeMirror merely scrolling the selection into view.
  source.scrollDOM.scrollTop += 17;
  await new Promise(resolve => setTimeout(resolve, 120));
  const top = source.scrollDOM.scrollTop;
  click('.file-tab[title="build/main.py"]');
  await until("generated tab", () => view().state.readOnly);
  click('[data-language="uc"]');
  await until("restored long source", () => visible(view()));
  await new Promise(resolve => setTimeout(resolve, 120));
  const restored = view();
  const after = restored.scrollDOM.scrollTop;
  if (foldedRanges(restored.state).size !== 1 || restored.state.selection.main.head !== anchor ||
      Math.abs(top - after) > 2) throw new Error("Fold or scroll changed " + top + " -> " + after);
  await report("scroll-px " + JSON.stringify({top, after}));
  click('.file-tab[title="src/main.uc"]');
}

async function checkPreview(view, lastBuild, report) {
  const text = () => view().state.doc.toString();
  async function showGenerated(split, message) {
    const from = text().indexOf(message);
    if (from < 0 || view().state.readOnly) throw new Error("Missing UC text " + JSON.stringify({
      message, split, readOnly:view().state.readOnly, fixture:text().slice(0,100),
    }));
    view().dispatch({selection:{anchor:from + 2}});
    const event = new KeyboardEvent("keydown", {key:"F12", code:"F12", altKey:true, bubbles:true, cancelable:true});
    view().contentDOM.dispatchEvent(event);
    if (!event.defaultPrevented) throw new Error("Alt+F12 was not handled");
    await until("generated statement from UC " + message + " split=" + split, () => {
      const side = document.querySelector("#side-code .cm-content");
      const generated = split ? side && EditorView.findFromDOM(side) : view();
      if (!generated?.state.readOnly) return false;
      const {doc, selection} = generated.state;
      const expected = doc.toString().indexOf('_uc_print("' + message + '")');
      return expected >= 0 && selection.main.head === expected;
    });
  }
  async function jumpFromString(preview, shiftKey) {
    const anchor = preview.state.doc.toString().indexOf("Hello from UC") + 2;
    if (anchor < 2) throw new Error("Missing generated string");
    preview.dispatch({ selection: {anchor} });
    const event = new KeyboardEvent("keydown", {key:"F12", code:"F12", shiftKey, bubbles:true, cancelable:true});
    preview.contentDOM.dispatchEvent(event);
    if (!event.defaultPrevented) throw new Error("Preview shortcut was not handled");
    await until("UC statement from generated string", () => !view().state.readOnly &&
      view().state.selection.main.head === text().indexOf("print("));
  }
  const click = selector => {
    const button = document.querySelector(selector);
    if (button.disabled) throw new Error("Disabled: " + selector);
    button.click();
  };
  let generation = 0;
  const generate = async () => {
    const previous = lastBuild();
    click("#build-project");
    await until("generate #" + (++generation), () => lastBuild() !== previous);
    if (lastBuild().severity === "error") throw new Error(lastBuild().message);
  };
  const edit = insert => {
    const from = text().indexOf('");');
    if (from < 0 || view().state.readOnly) throw new Error("Expected editable main.uc");
    view().dispatch({ changes: { from, insert }, userEvent: "input.type" });
  };
  if (text().trim() !== 'fn main() {\n    print("Hello from UC");\n}') throw new Error("Unexpected fixture");
  click("#new-project");
  const select = (id, value) => {
    const field = document.querySelector(id);
    field.value = value;
    field.dispatchEvent(new Event("change", {bubbles:true}));
  };
  select("#new-target", "rust");
  select("#new-split-mode", "function");
  const extraTarget = document.querySelector('[data-additional-target][value="javascript"]');
  extraTarget.click();
  select("#new-framework", "flask");
  if (document.querySelector("#new-target").value !== "python" ||
      document.querySelector("#new-split-mode").value !== "single" ||
      !extraTarget.disabled || extraTarget.checked || document.querySelector("#framework-note").hidden) {
    throw new Error("Flask compatibility constraints missing");
  }
  for (const template of ["flask-catalog", "fastapi-catalog"]) {
    select("#new-framework", template);
    if (!document.querySelector("#framework-note").textContent.includes("CATALOG.md") ||
        !extraTarget.disabled || extraTarget.checked) throw Error("Missing catalog setup or target constraints");
  }
  select("#new-framework", "fastapi");
  if (!document.querySelector("#framework-note").textContent.includes("README.md")) throw Error("Stale catalog instructions");
  if (!extraTarget.disabled || extraTarget.checked) throw Error("FastAPI allowed extra targets");
  select("#new-framework", "");
  if (document.querySelector("#new-target").value !== "rust" ||
      document.querySelector("#new-split-mode").value !== "function" ||
      extraTarget.disabled || !extraTarget.checked) throw new Error("Plain template choices lost");
  select("#new-target", "python");
  click("#create-cancel");
  await generate();
  if (!lastBuild().message.includes("created  build/main.py")) throw new Error(lastBuild().message);
  // Alternate a dirty split jump with an immediate build and a clean full-tab
  // jump. Restore the original text so subsequent recovery checks stay identical.
  const samples = {split:[],generate:[],full:[]};
  for (let i = 0; i < 12; i++) {
    const message = i === 11 ? "Hello from UC" : "Hello from UC round " + i;
    if (document.querySelector("#side-preview").hidden) click("#split-live");
    view().dispatch({changes:{from:text().indexOf("Hello"),to:text().indexOf('");'),insert:message},
      userEvent:"input.type"});
    let start = performance.now();
    await showGenerated(true, message);
    samples.split.push(Math.round(performance.now()-start));
    start = performance.now();
    await generate();
    samples.generate.push(Math.round(performance.now()-start));
    if (!lastBuild().message.includes("updated  build/main.py")) throw new Error(lastBuild().message);
    click("#split-live");
    start = performance.now();
    await showGenerated(false, message);
    samples.full.push(Math.round(performance.now()-start));
    click('[data-language="uc"]');
    await until("editable UC after round " + i, () => !view().state.readOnly && text().includes(message));
  }
  await report("rounds-ms " + JSON.stringify(samples));
  const preview = (contents, previewBase) => invoke("validate_source", {
    relativePath:"src/main.uc", contents, overrides:{}, preview:true, previewBase,
  });
  const firstPreview = await preview(text(), null);
  const whitespace = await preview(text() + "\n", firstPreview.preview_revision);
  if (!firstPreview.preview_revision || whitespace.preview_base !== firstPreview.preview_revision ||
      whitespace.outputs[0].contents !== null) throw new Error("Unchanged Python transferred twice");
  const skipped = await preview(text(), firstPreview.preview_revision);
  if (skipped.preview_base || skipped.outputs[0].contents !== firstPreview.outputs[0].contents) {
    throw new Error("Missing full preview after a skipped reply");
  }
  if (!document.querySelector("#side-preview").hidden) click("#split-live");
  await showGenerated(false, "Hello from UC");
  if (!text().includes('_uc_print("Hello from UC")')) throw new Error("Initial Python missing");
  click('[data-language="uc"]');
  if (document.querySelector("#side-preview").hidden) click("#split-live");
  edit(" x");
  await showGenerated(true, "Hello from UC x");
  await until("live split", () => {
    const content = document.querySelector("#side-code .cm-content");
    return content && EditorView.findFromDOM(content).state.doc.toString().includes('_uc_print("Hello from UC x")');
  });
  const saved = () => invoke("read_source", {relativePath: "src/main.uc"});
  await jumpFromString(EditorView.findFromDOM(document.querySelector("#side-code .cm-content")), false);
  await report(await timeSplit(view));
  await report(await checkContinuousTyping(view));
  await checkSlowSplit(view, saved);
  const warning = document.querySelector("#preview-warning");
  const literal = '"Hello from UC x"';
  const begin = text().indexOf(literal);
  const beforeError = await saved();
  async function rejectInvalidGeneration() {
    const previous = lastBuild();
    click("#build-project");
    await until("rejected invalid build", () => lastBuild() !== previous);
    if (lastBuild().severity !== "error" || !lastBuild().message.includes("Edits remain unsaved")) {
      throw new Error("Missing invalid source report " + lastBuild().message);
    }
    if (await saved() !== beforeError) throw new Error("Generate overwrote the last good UC source");
    if (!document.querySelector('.file-tab[title="src/main.uc"]').getAttribute("aria-label").includes("unsaved")) {
      throw new Error("Rejected edit lost its dirty marker");
    }
  }
  view().dispatch({changes:{from:begin, to:begin + literal.length, insert:"missing"}, userEvent:"input.type"});
  await rejectInvalidGeneration();
  await until("paused preview", () => !warning.hidden);
  if (!warning.textContent.includes("Showing last valid code") || !warning.textContent.includes("src/main.uc:2:11")) {
    throw new Error("Incorrect preview warning " + warning.textContent);
  }
  const sourceView = view();
  const depth = undoDepth(sourceView.state);
  for (const shiftKey of [false, true]) {
    sourceView.dispatch({selection:{anchor:shiftKey ? text().length : 0}});
    const event = new KeyboardEvent("keydown", {key:"F8", code:"F8", shiftKey, bubbles:true, cancelable:true});
    sourceView.contentDOM.dispatchEvent(event);
    if (!event.defaultPrevented || view() !== sourceView || !depth || undoDepth(view().state) !== depth ||
        view().state.selection.main.head !== text().indexOf("missing")) {
      throw new Error("Problem navigation lost the location or undo history");
    }
  }
  click('.file-tab[title="build/main.py"]');
  await rejectInvalidGeneration();
  if (warning.hidden || !text().includes('_uc_print("Hello from UC x")')) throw new Error("Unmarked stale Python");
  click("#preview-warning button");
  await until("jump from paused Python to UC", () => !view().state.readOnly &&
    view().state.selection.main.head === text().indexOf("missing"));
  view().dispatch({changes:{from:begin, to:begin + "missing".length, insert:'"Hello from UC y"'}, userEvent:"input.type"});
  await until("preview correction", () => warning.hidden &&
    document.querySelector("#side-code .cm-content")?.textContent.includes('_uc_print("Hello from UC y")'));
  view().dispatch({changes:{from:begin, to:begin + literal.length, insert:literal}, userEvent:"input.type"});
  await until("return to valid preview", () => warning.hidden &&
    document.querySelector("#side-code .cm-content")?.textContent.includes('_uc_print("Hello from UC x")'));
  if (!(await saved()).includes('print("Hello from UC")')) throw new Error("Live split saved the source");
  edit("D");
  click(".target-tab");
  const updated = () => view().state.readOnly && text().includes('_uc_print("Hello from UC xD")');
  await until("immediate tab switch", updated);
  await jumpFromString(view(), true);
  click('.file-tab[title="build/main.py"]');
  await until("return to unsaved preview", updated);
  click('.dock-tab[data-panel="architecture"]');
  const graph = document.querySelector("#architecture-panel");
  const diagram = graph.querySelector("svg");
  if (!diagram || !diagram.textContent.includes("Unsaved") || diagram.querySelectorAll("g").length !== 5) {
    throw new Error("Missing live generation graph " + graph.textContent);
  }
  const filter = graph.querySelector("input");
  filter.value = "main.uc";
  filter.dispatchEvent(new Event("input"));
  const filtered = graph.querySelector("svg");
  if (filtered.querySelectorAll("g").length !== 2) throw new Error("Unexpected graph filter");
  for (const format of ["svg","png"]) {
    const blob = await graphBlob(filtered,format);
    if (blob.size < 100 || !blob.type.startsWith("image/")) throw new Error("Empty " + format);
  }
  filtered.querySelector('g[aria-label="Open src/main.uc"]').dispatchEvent(new MouseEvent("click"));
  await until("graph source", () => !view().state.readOnly && text().includes("Hello from UC xD"));
  const original = text();
  const extra = 'import "src/scroll.uc";\nfn caller() { section(); }\n';
  const mode = graph.querySelector("select");
  function choose(value) {
    mode.value = value;
    mode.dispatchEvent(new Event("change"));
  }
  choose("calls");
  view().dispatch({changes:{from:0, insert:extra}});
  const section = () => graph.querySelector('g[aria-label="Open section in src/scroll.uc"]');
  await until("unsaved function call", section);
  choose("imports");
  if (!graph.querySelector('g[aria-label="Open src/scroll.uc"]')) throw new Error("Missing UC import");
  choose("workflow");
  const picker = graph.querySelector("#flow-function");
  await until("main workflow", () => picker.value === "main" && graph.textContent.includes("call print"));
  picker.value = "caller";
  picker.dispatchEvent(new Event("change"));
  const step = () => graph.querySelector('g[aria-label^="Open call section at line 2"]');
  await until("caller workflow", step);
  step().dispatchEvent(new MouseEvent("click"));
  await until("workflow navigation", () => view().state.selection.main.head === text().indexOf("section();"));
  choose("calls");
  section().dispatchEvent(new MouseEvent("click"));
  await until("callee declaration", () => text().startsWith("export fn section") &&
    view().state.selection.main.head === text().indexOf("section"));
  click('.file-tab[title="src/main.uc"]');
  view().dispatch({changes:{from:0,to:extra.length,insert:""}});
  await until("removed call", () => graph.textContent.includes("No matching connections."));
  if (text() !== original) throw new Error("Graph navigation changed the buffer");
  choose("generation");
  const graphOutput = () => graph.querySelector('g[aria-label="Open build/main.py"]');
  await until("graph after source validation", graphOutput);
  graphOutput().dispatchEvent(new MouseEvent("click"));
  await until("graph output", updated);
  if (!(await saved()).includes('print("Hello from UC")')) throw new Error("Tab switch saved the source");
  await generate();
  await until("Python after Generate", updated);
  if (!lastBuild().message.includes("updated  build/main.py")) throw new Error(lastBuild().message);
  await generate();
  if (!lastBuild().message.includes("All outputs are up to date.")) throw new Error(lastBuild().message);
  // Generate with an open background tab before the typing timer can fire.
  click('[data-language="uc"]');
  edit("!");
  const edited = text();
  const bang = edited.indexOf("!");
  view().dispatch({selection:{anchor:bang, head:bang+1}});
  await generate();
  if (!lastBuild().message.includes("updated  build/main.py")) throw new Error(lastBuild().message);
  click('.file-tab[title="build/main.py"]');
  if (!text().includes('_uc_print("Hello from UC xD!")')) throw new Error("Stale after immediate Generate");
  click('[data-language="uc"]');
  if (view().state.selection.main.from !== bang || view().state.selection.main.to !== bang+1 ||
      !undo(view()) || text() !== edited.replace("!", "")) throw new Error("Lost UC selection or undo after Python tab");
  click('.file-tab[title="build/main.py"]');
  await until("Python after undo", updated);
  click('.file-tab[title="src/main.uc"]');
  if (!redo(view()) || text() !== edited || !undo(view()) || text() !== edited.replace("!", "")) {
    throw new Error("Lost redo after Python tab");
  }
  await generate();
  click('.file-tab[title="build/main.py"]');
  await until("restored output", updated);
  await checkLongTab(view, click, report);

  // Simulate another writer after both buffers are dirty. A conflict in the
  // second file must leave the first source untouched until explicit retry.
  click('.file-tab[title="src/main.uc"]');
  const baseline = await saved();
  view().dispatch({changes:{from:text().length, insert:"// batch\n"}, userEvent:"input.type"});
  click('.source-item[title="src/z.uc"]');
  await until("second source", () => text() === "// original\n");
  view().dispatch({changes:{from:0, to:text().length, insert:"// studio\n"}, userEvent:"input.type"});
  view().dispatch({selection:{anchor:3,head:8}});
  click('[data-language="target"]');
  if (!view().state.readOnly) throw new Error("Missing generated tab during batch");
  click('[data-language="uc"]');
  if (view().state.readOnly || text() !== "// studio\n" ||
      view().state.selection.main.anchor !== 3 || view().state.selection.main.head !== 8) {
    throw new Error("UC switch lost the second dirty buffer or its selection");
  }
  const path = "src/z.uc";
  const disk = "// external\n";
  await invoke("save_sources", {edits:[{path, expected:"// original\n", contents:disk}]});
  click("#build-project");
  const merge = document.querySelector("#merge-dialog");
  await until("batch conflict", () => merge.open);
  const checkpoint = await invoke("get_recovery_snapshot");
  if (checkpoint.files.length !== 2 ||
      !checkpoint.files.some(file => file.path === path && file.contents === "// studio\n" && !file.diskMatches) ||
      !checkpoint.files.some(file => file.path === "src/main.uc" && file.contents.includes("// batch") && file.diskMatches)) {
    throw new Error("Missing pre-save recovery copy for the two dirty buffers");
  }
  if (await saved() !== baseline || document.querySelector("#merge-path").textContent !== path) {
    throw new Error("Partial save or wrong merge target");
  }
  click("#merge-use-mine");
  click("#merge-apply");
  await until("reviewed batch", () => !merge.open && !document.querySelector("#build-project").disabled);
  if (await saved() !== baseline || await invoke("read_source", {relativePath:path}) !== disk) {
    throw new Error("Merge review wrote to disk");
  }
  await generate();
  if (!(await saved()).includes("// batch") || await invoke("read_source", {relativePath:path}) !== "// studio\n") {
    throw new Error("Retry did not save both buffers");
  }
  click('.file-tab[title="build/main.py"]');
}

// Native checker parsing is exercised with actual tools in native.rs. This
// fixture tests the UI independently without executing anything from PATH.
async function checkDiagnosticJump(view, openOrigin) {
  const { root } = await invoke("get_workspace_session");
  const source = await invoke("read_source", {relativePath:"src/main.uc"});
  const dialog = document.querySelector("#tool-dialog").cloneNode(true);
  dialog.removeAttribute("id");
  document.body.append(dialog);
  try {
    const open = toolchainDialog(dialog, async command => {
      if (command === "find_toolchains") return [{target:"python", paths:["fixture"], minimum:[3,12,0]}];
      if (command === "begin_validation") return 1;
      if (command === "validate_generated") return {
        success:false, detail:"Fixture diagnostic",
        origin:{path:"src/main.uc", line:1, character:4, hash:recoveryContentHash(source)},
      };
      throw new Error("Unexpected request " + command);
    }, () => ({root, targets:["python"], active:"python", sources:() => ({})}), openOrigin);
    await open();
    dialog.querySelector(".tool-validate").click();
    const jump = () => [...dialog.querySelectorAll("button")].find(button =>
      !button.hidden && button.textContent.includes("Open UC statement · src/main.uc:2:5"));
    await until("diagnostic link", jump);
    jump().click();
    await until("mapped statement", () => !view().state.readOnly &&
      view().state.selection.main.head === view().state.doc.toString().indexOf("print("));
  } finally {
    dialog.remove();
  }
}

async function checkRecentProjects(view, id, original) {
  const find = selector => document.querySelector(selector);
  const recent = () => {
    find("#recent-projects").click();
    const input = find("#recent-dialog input");
    input.value = id.toUpperCase();
    input.dispatchEvent(new Event("input"));
    return [...document.querySelectorAll("#recent-dialog .recent-open")];
  };
  const initial = () => recent().find(button => button.title.endsWith(id));
  const root = initial();
  if (!root || root.disabled || !root.textContent.includes("tabs")) throw Error("Missing recent workspace tabs");
  root.nextElementSibling.click();
  const pinned = find("#recent-dialog .recent-open");
  if (pinned.title !== root.title || !pinned.textContent.includes("Pinned")) throw Error("Pin did not move project");
  find("#recent-dialog .close-button").click();
  view().dispatch({changes:{from:0,insert:"// recent guard\n"}});
  initial().click();
  await until("recent project guard", () => find("#unsaved-workspace-dialog").open);
  find("#unsaved-workspace-cancel").click();
  if (!view().state.doc.toString().startsWith("// recent guard") || !undo(view()) ||
      view().state.doc.toString() !== original) throw Error("Cancelled project switch changed the draft");
  initial().click();
  await until("recent caller restored", () => !find("#recent-projects").disabled &&
    view()?.state.doc.toString().includes("caller() { section(); }") &&
    find('.file-tab[title="src/scroll.uc"]') && find('.file-tab[title="src/main.uc"]'));
  const catalog = recent().find(button => button.title.endsWith("flask-catalog"));
  if (!catalog || catalog.disabled) throw Error("Missing recent catalog");
  catalog.click();
  await until("catalog reopened", () => !find("#recent-projects").disabled && view()?.state.doc.toString() === original);
  initial().parentElement.querySelector(".recent-remove").click();
  if ([...document.querySelectorAll("#recent-dialog .recent-open")].some(el => el.title === root.title))
    throw Error("Recent project was not removed");
  find("#recent-dialog .close-button").click();
}

async function checkRenameRestoration(view) {
  const select = selector => document.querySelector(selector);
  select('.source-item[title="src/scroll.uc"]').click();
  await until("rename declaration", () => view().state.doc.lines > 1200 && !view().state.readOnly);
  const initial = view().state.doc.toString();
  const rename = async (from, to) => {
    view().dispatch({selection:{anchor:view().state.doc.toString().indexOf(from) + 1}});
    select("#rename-symbol").click();
    await until("rename dialog", () => select("#rename-dialog").open);
    if (select("#rename-name").value !== from) throw Error("Unexpected rename target");
    select("#rename-name").value = to;
    select("#rename-submit").click();
    await until("renamed declaration", () => !select("#rename-dialog").open &&
      view().state.doc.toString().includes("fn " + to + "("));
  };
  await rename("section", "renamedSection");
  if (document.querySelectorAll(".dirty-tab-marker").length !== 2)
    throw Error("Expected the declaration and caller to be unsaved");
  if (!undo(view()) || view().state.doc.toString() !== initial || select(".dirty-tab-marker"))
    throw Error("Rename undo did not restore both files");
  const closeTab = async path => {
    const selector = `.file-tab[title="src/${path}.uc"]`;
    select(selector).querySelector(".tab-close").click();
    await until("close " + path, () => !select(selector));
  };
  const shortcut = key => window.dispatchEvent(new KeyboardEvent("keydown",
    {key, ctrlKey:true, shiftKey:true, cancelable:true}));
  const cursor = view().state.selection.main.head;
  await closeTab("usage");
  redo(view());
  if (view().state.doc.toString() !== initial || !select("#toast").textContent.includes("usage.uc"))
    throw Error("Closed caller did not block redo");
  await closeTab("scroll");
  shortcut("t");
  await until("reopen initiating tab", () => view().state.doc.toString() === initial);
  if (view().state.selection.main.head !== cursor) throw Error("Reopened tab lost its selection");
  shortcut("p");
  await until("commands", () => select("#command-palette-dialog").open);
  const query = select("#command-palette-query");
  query.value = "Reopen closed tab";
  query.dispatchEvent(new Event("input",{bubbles:true}));
  select("#command-palette-results .command-option").click();
  await until("reopen caller", () => view().state.doc.toString().includes("caller() { section(); }"));
  select('.file-tab[title="src/scroll.uc"]').click();
  await until("restored rename history", () => view().state.doc.toString() === initial);
  if (!redo(view()) || document.querySelectorAll(".dirty-tab-marker").length !== 2)
    throw Error("Rename redo did not restore both drafts");
  const open = async (path, expected) => {
    select(`.source-item[title="src/${path}.uc"]`).click();
    await until("open " + path, () => !view().state.readOnly && view().state.doc.toString().includes(expected));
  };
  await open("usage", "caller() { renamedSection(); }");
  const caller = view().state.doc.toString();
  view().dispatch({changes:{from:caller.length,insert:"// independent edit\n"}});
  await open("scroll", "fn renamedSection(");
  undo(view());
  if (!view().state.doc.toString().includes("fn renamedSection(") ||
      !select("#toast").textContent.includes("usage.uc")) throw Error("Partial undo after caller edit");
  await open("usage", "// independent edit");
  if (!undo(view()) || view().state.doc.toString() !== caller) throw Error("Independent edit was lost");
  await open("scroll", "fn renamedSection(");
  if (!undo(view()) || view().state.doc.toString() !== initial || select(".dirty-tab-marker"))
    throw Error("Blocked undo consumed the rename");
  if (!redo(view())) throw Error("Missing rename redo");
  await rename("renamedSection", "section");
  if (view().state.doc.toString() !== initial || select(".dirty-tab-marker") ||
      !select("#save-file").disabled || !select("#live-plan-status").hidden)
    throw Error("Restoring a project rename left a draft");
  select('.source-item[title="src/usage.uc"]').click();
  await until("restored caller", () => view().state.doc.toString().includes("caller() { section(); }"));
}

async function checkProjectSearch(view, initial, saved) {
  const find = id => document.querySelector("#project-search-" + id);
  if (document.querySelector("#auto-generate").checked) document.querySelector("#auto-generate").click();
  if (document.querySelector("#side-preview").hidden) document.querySelector("#split-live").click();
  const draft = initial.replace("print(", 'print("draft_marker"); print(') + "\n// 🌿 Leaf2 Leaf20s _Leaf7 leaf3 Leaf42\n";
  const editor = view();
  editor.dispatch({changes:{from:0, to:editor.state.doc.length, insert:draft}});
  window.dispatchEvent(new KeyboardEvent("keydown", {key:"f", ctrlKey:true, shiftKey:true, cancelable:true}));
  await until("project search", () => find("dialog").open);
  const query = find("query");
  const search = async text => {
    query.value = text;
    query.dispatchEvent(new Event("input", {bubbles:true}));
    find("submit").click();
    await until("search response", () => !find("submit").disabled);
  };
  const count = () => find("results").querySelectorAll(".project-search-option").length;
  await search("leaf");
  if (count() !== 5) throw Error("Unsaved project search failed: " + find("summary").textContent);
  find("regex").click();
  if (count()) throw Error("Search options retained stale matches");
  await search("(");
  if (!find("summary").textContent.includes("Invalid regular expression")) throw Error("Missing pattern error");
  find("word").click();
  await search("Leaf[0-9]+");
  if (count() !== 3) throw Error("Word boundary mismatch: " + find("summary").textContent);
  find("case").click();
  await search("Leaf[0-9]+");
  if (count() !== 2) throw Error("Case mismatch: " + find("summary").textContent);
  find("results").querySelector(".project-search-option").click();
  await until("UTF-16 search selection", () => !find("dialog").open &&
    view().state.selection.main.from === draft.indexOf("Leaf2") &&
    view().state.sliceDoc(view().state.selection.main.from, view().state.selection.main.to) === "Leaf2");
  if (await saved() !== initial) throw Error("Search wrote the draft to disk");
  const save = document.querySelector("#save-file");
  const auto = document.querySelector("#auto-generate");
  const dirty = () => document.querySelector("#dirty-indicator").textContent === "Unsaved";
  const preview = () => document.querySelector("#side-code .cm-content")?.textContent ?? "";
  const plan = document.querySelector("#live-plan-status");
  await until("draft split preview", () => preview().includes("draft_marker") && dirty() && !save.disabled);
  if (!auto.checked) auto.click();
  if (!undo(view()) || view().state.doc.toString() !== initial || dirty() || !save.disabled || !plan.hidden)
    throw Error("Undo left a clean draft marked unsaved");
  await until("restored split preview", () => preview().includes("print") && !preview().includes("draft_marker"));
  if (!redo(view()) || !dirty() || save.disabled || plan.hidden) throw Error("Redo lost the draft");
  view().dispatch({changes:{from:0, to:view().state.doc.length, insert:initial}});
  if (!save.disabled || dirty() || !plan.hidden) throw Error("Manual restoration did not clear the draft");
  await new Promise(resolve => setTimeout(resolve, Number(document.querySelector("#auto-generate-debounce").value) + 350));
  if (await saved() !== initial || !save.disabled || dirty() || !plan.hidden || preview().includes("draft_marker"))
    throw Error("Late draft work survived restoration");
  if (auto.checked) auto.click();
}

export async function checkSetup(begin, reopen, folder, view) {
  const find = id => document.getElementById(id);
  const click = id => find(id).click();
  begin();
  if (!find("setup").open || find("setup-progress").textContent !== "1 / 3") throw Error("Missing first run");
  find("setup-language").value = "de";
  find("setup-language").dispatchEvent(new Event("change"));
  if (find("setup-title").textContent !== "Studio einrichten") throw Error("Setup localization");
  click("setup-model");
  if (!find("local-model").open || find("local-provider").value !== "off") throw Error("Chat not off at startup");
  find("local-provider").value = "ollama";
  find("local-provider").dispatchEvent(new Event("change"));
  find("local-port").value = import.meta.env.UC_PREVIEW_MODEL_PORT;
  find("local-name").value = "fixture";
  click("local-save");
  await until("provider settings closed", () => !find("local-model").open);
  click("setup-appearance");
  if (!find("appearance").open) throw Error("No nested appearance settings");
  document.querySelector("#appearance [data-cancel]").click();
  await until("appearance closed", () => !find("appearance"));
  find("setup-language").value = "en";
  find("setup-language").dispatchEvent(new Event("change"));
  click("setup-next");
  await until("tool inventory", () => find("setup-tools").querySelectorAll("[data-found]").length === 3);
  click("setup-next");
  find("setup-target").value = "javascript";
  click("setup-browse");
  await until("parent folder selected", () => find("setup-folder").textContent === folder);
  click("setup-example");
  if (!find("create-dialog").open || find("new-target").value !== "javascript" ||
      find("new-name").value !== "hello-uc" || find("create-location").textContent !== folder ||
      find("new-git").checked || find("new-generation").value !== "manual") throw Error("Example review");
  click("create-submit");
  await until("first-run example created", () => find("project-name").textContent === "hello-uc" &&
    view()?.state.doc.toString().includes("Hello from UC") && !find("build-project").disabled);
  document.querySelector('[data-panel="chat"]').click();
  const start = view().state.doc.toString().indexOf("Hello from UC");
  view().dispatch({selection:{anchor:start,head:start+5}});
  find("chat-input").value = "Question";
  click("chat-review");
  await until("question review", () => find("chat-confirm").open);
  if (find("chat-body").textContent.includes("Hello")) throw Error("Selection disclosed by default");
  click("chat-cancel");
  click("chat-selection");
  click("chat-review");
  await until("selection review", () => find("chat-confirm").open);
  if (JSON.parse(find("chat-body").textContent).messages[0].content !== "Question\n\nUC:\nHello")
    throw Error("Unexpected chat payload");
  click("chat-send");
  await until("model reply", () => find("chat-log").textContent.includes("<b>test reply</b>"));
  if (find("chat-log").querySelector("b") || !find("chat-log").textContent.includes("8 / 3") ||
      find("chat-selection").checked || find("chat-history").checked) throw Error("Reply rendering or context reset");
  const beforeEdit = view().state.doc;
  find("chat-mode").value = "edit";
  find("chat-input").value = "Change greeting";
  click("chat-selection");
  click("chat-review");
  // A later cursor move must not change the reviewed range.
  view().dispatch({selection:{anchor:0}});
  await until("edit request", () => find("chat-confirm").open);
  click("chat-send");
  const editButton = () => find("chat-log").querySelector(".chat-edit-review");
  await until("edit reply", () => editButton() && !editButton().disabled);
  for (const action of ["compare-close","compare-restore"]) {
    editButton().click();
    await until("edit diff", () => {
      if (!editButton().disabled) throw Error(find("chat-log").textContent);
      return find("compare-dialog").open;
    });
    if (find("compare-right").textContent !== "Proposed UC" || view().state.doc !== beforeEdit)
      throw Error("Unexpected preview or premature edit");
    click(action);
    await until("edit decision", () => !find("compare-dialog").open && !editButton()?.disabled);
  }
  if (editButton() || !view().state.doc.toString().includes("Goodbye from UC") ||
      !undo(view()) || !view().state.doc.eq(beforeEdit)) throw Error("Apply or undo failed: " + find("chat-log").textContent);
  find("chat-mode").value = "ask";
  view().dispatch({changes:{from:0,insert:"// unsaved fixture\n"}});
  find("chat-input").value = "Review file";
  async function attach(origin) {
    click("chat-attach");
    const picker = find("chat-source");
    if (picker.options.length !== 2 || !find("chat-disk").disabled) throw Error("Unexpected source list");
    picker.selectedIndex = 1;
    picker.dispatchEvent(new Event("change"));
    click("chat-" + origin);
    await until("file attached", () => !find("chat-files").open);
    click("chat-review");
    await until("file review", () => find("chat-confirm").open);
    const content = JSON.parse(find("chat-body").textContent).messages[0].content;
    const [file] = JSON.parse(content.split("UC files (JSON):\n")[1]);
    if (file.origin !== origin || !file.path.endsWith("main.uc") ||
        file.text.includes("unsaved fixture") !== (origin === "editor")) throw Error("Incorrect attachment");
  }
  await attach("editor");
  click("chat-cancel");
  find("chat-attachments").querySelector("button").click();
  if (find("chat-attachments").childElementCount) throw Error("Removal failed");
  await attach("disk");
  click("chat-send");
  await until("attachment reply", () => find("chat-log").children.length === 3);
  if (find("chat-attachments").childElementCount || !undo(view()) || !view().state.doc.eq(beforeEdit))
    throw Error("Attachment reset or source changed");
  view().dispatch({changes:{from:0,insert:'fn draftOnly() { print("hidden body"); }\n'}});
  const projectPanel = find("chat-project");
  projectPanel.open = true;
  const choose = name => projectPanel.querySelector('input[value="' + name + '"]');
  if (!choose("buffers").disabled || projectPanel.querySelector(":checked")) throw Error("Context should be off");
  choose("settings").click();
  choose("functions").click();
  find("chat-input").value = "Inspect calls";
  for (const dirty of [false,true]) {
    if (dirty) choose("buffers").click();
    click("chat-review");
    await until("metadata review", () => {
      if (!find("chat-review").disabled) throw Error(find("chat-status").textContent);
      return find("chat-confirm").open;
    });
    const text = JSON.parse(find("chat-body").textContent).messages[0].content;
    const metadata = JSON.parse(text.split("UC project (JSON):\n")[1]);
    if (metadata.target !== "javascript" || !metadata.settings.targets.includes("javascript") ||
        metadata.functions.some(fn => fn.name === "draftOnly") !== dirty ||
        !metadata.functions.some(fn => fn.name === "main") || metadata.models || metadata.routes ||
        /Hello from UC|hidden body|hash|hello-uc/.test(text)) throw Error("Project metadata isolation");
    click(dirty ? "chat-send" : "chat-cancel");
  }
  await until("context reply", () => find("chat-log").children.length === 4);
  if (projectPanel.open || projectPanel.querySelector(":checked") || !undo(view()) ||
      !view().state.doc.eq(beforeEdit)) throw Error("Unexpected context state after send");
  click("chat-settings");
  find("local-provider").value = "off";
  find("local-provider").dispatchEvent(new Event("change"));
  click("local-save");
  if (find("chat-log").textContent || !find("chat-review").disabled) throw Error("Chat not cleared");
  const beforeRun = view().state.doc;
  const draft = 'fn main() { print("draft"); }\n@test fn broken() { print("🌿"); assert(false, "sample"); }\n@test fn busy() { while (true) {} }';
  view().dispatch({changes:{from:0,to:beforeRun.length,insert:draft}});
  const ready = () => until("direct review", () => {
    if (!find("direct-refresh").disabled && find("direct-start").disabled)
      throw Error("Direct review: "+find("direct-status").textContent);
    return !find("direct-start").disabled;
  });
  const directResult = async expected => {
    click("direct-start");
    await ready();
    if (find("direct-output").textContent !== expected)
      throw Error("UC execution: " + find("direct-status").textContent + find("direct-output").textContent);
  };
  click("run-uc");
  await ready();
  if (find("direct-draft").checked || find("direct-warning").hidden ||
      find("direct-entry").options.length !== 1 || find("direct-output").textContent)
    throw Error("Draft was not excluded or program started without confirmation");
  await directResult("Hello from UC\n");
  click("direct-draft");
  await ready();
  if (!find("direct-drafts").textContent.includes("main.uc") || find("direct-entry").options.length !== 3)
    throw Error("Draft test discovery");
  await directResult("draft\n");
  find("direct-entry").value = "busy";
  click("direct-start");
  click("direct-stop");
  if (find("direct-status").textContent !== "Run stopped.") throw Error("Direct stop");
  click("direct-refresh");
  await ready();
  find("direct-entry").value = "broken";
  await directResult("🌿\n");
  if (!find("direct-status").textContent.includes("UC assertion failed: sample") || find("direct-origin").hidden)
    throw Error("Direct failure location");
  click("direct-origin");
  await until("direct error jump", () => !find("direct-dialog").open &&
    view().state.selection.main.head === draft.indexOf("assert"));
  if (!undo(view()) || !view().state.doc.eq(beforeRun)) throw Error("Direct execution mutated source");
  const debugDraft = [
    "fn twice(n: Int) -> Int {", "    let v = n * 2;", "    return v;", "}",
    "fn main() {", "    print(twice(1));", "    print(twice(2));",
    '    assert(false, "debug fixture");', "}",
    "@test fn loopTest() { while (true) {} }",
    '@test fn watchTest() { let items = [Entry("first"), Entry("last")]; print(items[0].label); }',
    "model Entry { label: String }",
  ].join("\n");
  view().dispatch({changes:{from:0,to:beforeRun.length,insert:debugDraft}});
  const command = name => document.querySelector('#debug-dialog [data-debug="' + name + '"]').click();
  async function debugEntry(name,line) {
    click("run-uc");
    await ready();
    click("direct-draft");
    await ready();
    find("direct-entry").value = name;
    click("direct-debug");
    await until("UC debugger entry", () => {
      if (find("debug-state")?.dataset.phase === "closed") throw Error(find("debug-state").textContent);
      return find("debug-position")?.textContent.startsWith(line + ":");
    });
  }
  await debugEntry("",6);
  if (!find("debug-title").textContent.includes("javascript") || find("debug-dialog").dataset.pid)
    throw Error("Unexpected UC debugger profile");
  find("debug-condition").value = "n == 2";
  const point = document.querySelector('#debug-code [aria-label="Breakpoint line 3"]');
  point.click();
  await until("UC breakpoint", () => point.getAttribute("aria-pressed") === "true");
  command("stepIn");
  await until("UC nested frame", () => find("debug-position").textContent === "2:5" &&
    find("debug-locals").textContent.includes("n = 1") && find("debug-stack").children.length === 2);
  command("next");
  await until("UC step over", () => find("debug-position").textContent === "3:5" &&
    find("debug-locals").textContent.includes("v = 2"));
  command("stepOut");
  await until("UC step out", () => find("debug-position").textContent === "7:5");
  command("continue");
  await until("UC conditional stop", () => find("debug-state").textContent.includes("breakpoint") &&
    find("debug-locals").textContent.includes("n = 2"));
  find("debug-watch").querySelector("input").value = "v";
  find("debug-watch").requestSubmit();
  await until("UC watch", () => find("debug-value").textContent === "v = 4");
  command("continue");
  await until("UC trap", () => find("debug-state").textContent.includes("debug fixture") &&
    find("debug-code").querySelector("mark")?.textContent === "assert");
  if (find("debug-output").textContent !== "2\n4\n") throw Error("UC debug output mismatch");
  click("debug-close");
  await until("UC debug closed", () => !find("debug-dialog"));
  await debugEntry("watchTest",11);
  command("next");
  await until("UC watch frame", () => find("debug-locals").textContent.includes("items ="));
  const watch = find("debug-watch");
  watch.querySelector("input").value = "items[length(items)-1].label";
  watch.requestSubmit();
  await until("UC field", () => find("debug-value").textContent === 'items[length(items)-1].label = "last"');
  watch.querySelector("input").value = "twice(1)";
  watch.requestSubmit();
  await until("UC rejected call", () => find("debug-value").textContent.includes("Only length"));
  click("debug-close");
  await until("UC watch closed", () => !find("debug-dialog"));
  await debugEntry("loopTest",10);
  command("continue");
  click("debug-pause");
  await until("UC pause", () => find("debug-state").textContent.includes("pause"));
  click("debug-stop");
  await until("UC debugger stop", () => find("debug-state").dataset.phase === "closed");
  click("debug-close");
  await until("UC test debug closed", () => !find("debug-dialog"));
  if (!undo(view()) || !view().state.doc.eq(beforeRun)) throw Error("Debugger changed source");


  document.querySelector('[data-panel="problems"]').click();
  click("new-project");
  if (find("create-location").textContent !== folder || find("new-target").value !== "javascript" ||
      find("new-name").value !== "my-uc-project") throw Error("Project defaults not reused");
  click("create-cancel");
  await until("close example review", () => !find("create-dialog").open);
  reopen();
  click("setup-next");
  click("setup-next");
  click("setup-clear");
  find("setup-target").value = "python";
  click("setup-finish");
  click("new-project");
  if (find("create-location").textContent !== "Choose a parent folder" || find("new-target").value !== "python")
    throw Error("Reset setup defaults");
  click("create-cancel");
  await until("send fixture", () => !find("create-dialog").open);
}

export async function checkDesktop(id, view, lastBuild, report, openOrigin, chooseFixtureFolder) {
  const stage = localStorage.getItem(id) || (import.meta.env.UC_PREVIEW_CATALOG ? "flask-catalog" : "save");
  const close = () => getCurrentWindow().close();
  const dialog = document.querySelector("#unsaved-workspace-dialog");
  const saved = () => invoke("read_source", {relativePath: "src/main.uc"});
  const initial = await saved();
  const heldText = '// 🌱 <draft>\nfn kept() { print("unavailable"); }\n';
  if (stage === "interrupt") {
    // Model a stopped batch with one successful file and one remaining draft.
    const {root} = await invoke("get_workspace_session");
    const files = [
      {path:"src/z.uc", contents:"// studio\n", baselineHash:recoveryContentHash("// external\n")},
      {path:"src/zz.uc", contents:heldText, baselineHash:recoveryContentHash("// moved\n")},
      {path:"src/main.uc", contents:initial + "// restored draft\n", baselineHash:recoveryContentHash(initial)},
    ];
    await invoke("save_recovery_snapshot", {workspaceRoot:root, files});
    localStorage.setItem(id, "recover");
    await report(stage);
    await getCurrentWindow().destroy();
    return;
  }
  if (["recover", "retain", "discardHeld"].includes(stage)) {
    const recovery = document.querySelector("#recovery-dialog");
    const rows = [...recovery.querySelectorAll("li")];
    const unavailable = recovery.querySelector(".recovery-file-unavailable button");
    if (!recovery.open || !unavailable || rows.length !== (stage === "recover" ? 2 : 1)) {
      throw new Error("Missing retained draft or unexpected completed file");
    }
    unavailable.click();
    const preview = document.querySelector("#draft-text");
    if (!preview.readOnly || preview.value !== heldText || preview.closest("[hidden]")) {
      throw new Error("Missing read-only recovery text");
    }
    if (stage !== "recover") {
      const keep = document.querySelector("#recovery-restore");
      if (keep.textContent !== "Keep for later" || keep.disabled) throw new Error("Missing keep option");
      (stage === "retain" ? keep : document.querySelector("#recovery-discard")).click();
      await until("held draft decision", () => !recovery.open && !preview.value);
      localStorage.setItem(id, stage === "retain" ? "discardHeld" : "clean");
      await report(stage);
      await close();
      return;
    }
    if (rows[0].textContent !== "src/main.uc") throw new Error("Wrong recoverable source");
    if (!document.querySelector("#auto-generate").checked) throw new Error("Expected Auto Generate on restart");
    document.querySelector("#recovery-restore").click();
    await until("restored draft", () => !recovery.open && view().state.doc.toString().includes("// restored draft"));
    if (document.querySelector("#dirty-indicator").textContent !== "Unsaved") throw new Error("Restored file marked clean");
    view().dispatch({changes:{from:view().state.doc.length, insert:"// review\n"}, userEvent:"input.type"});
    await new Promise(resolve => setTimeout(resolve, 3500));
    if (await saved() !== initial) throw new Error("Auto Generate wrote a recovered buffer");
    await close();
    await until("discard recovery prompt", () => dialog.open);
    localStorage.setItem(id, "retain");
    await report(stage);
    document.querySelector("#unsaved-workspace-discard").click();
    return;
  }
  const movedText = "// studio\n// after move 🌿\n";
  if (stage === "moveDraft") {
    const find = selector => document.querySelector(selector);
    const source = '.source-item[title="src/z.uc"]';
    find(source).click();
    await until("open before move", () => view().state.doc.toString() === "// studio\n");
    await report("move-z");
    await until("moved source", () => !find("#save-copy").hidden);
    find("#preview-project").click();
    await until("removed from plan", () => !find(source) && !view().state.readOnly);
    async function expectSnapshot(text, clean) {
      for (let i=0; i<50; i++) {
        const snapshot = await invoke("get_recovery_snapshot");
        const draft = snapshot.unavailable.find(item => item.path === "src/z.uc");
        if (draft?.contents === text && Boolean(draft.missingOriginal) === clean) return;
        await new Promise(resolve => setTimeout(resolve, 100));
      }
      throw Error("Missing recovery after plan refresh, clean=" + clean);
    }
    await expectSnapshot("// studio\n", true);
    view().dispatch({changes:{from:0, to:view().state.doc.length, insert:movedText}, userEvent:"input.type"});
    await expectSnapshot(movedText, false);
    localStorage.setItem(id, "moveRestart");
    await report(stage);
    await getCurrentWindow().destroy();
    return;
  }
  if (stage === "moveRestart") {
    const find = selector => document.querySelector(selector);
    if (!find("#recovery-dialog").open) throw Error("Missing recovery after interruption");
    find(".recovery-file-unavailable button").click();
    if (find("#draft-text").value !== movedText || find("#draft-save").disabled || !find("#draft-save").onclick)
      throw Error("Moved draft not available for export");
    find("#recovery-discard").click();
    await until("discard moved draft", () => !find("#recovery-dialog").open && !find("#draft-save").onclick);
    if ((await invoke("get_recovery_snapshot")).unavailable.length) throw Error("Moved draft survived discard");
    localStorage.setItem(id, "testsPanel");
    await report(stage);
    await close();
    return;
  }
  if (stage === "migration") {
    const find = id => document.querySelector("#"+id);
    const root = import.meta.env.UC_PREVIEW_FIXTURE;
    find("new-project").click();
    find("native-import").click();
    await until("Python inventory", () => find("mig-python")?.options.length);
    find("mig-python").value = import.meta.env.UC_PREVIEW_PYTHON;
    if (!find("mig-python").value) throw Error("Configured Python missing from inventory");
    const source = root+"\\existing";
    find("mig-root").value = source;
    find("mig-root").dispatchEvent(new Event("input"));
    find("mig-scan").click();
    const check = () => { if (find("mig-error")?.textContent) throw Error(find("mig-error").textContent); };
    await until("migration preview", () => { check(); return !find("mig-results").hidden; });
    if (!find("mig-code").textContent.includes("tags: Array<String>") ||
        !find("mig-overview").textContent.includes("fastapi") ||
        !find("mig-details").textContent.includes("positive · rules.py:1") ||
        !find("mig-details").textContent.includes("/items")) throw Error("Missing migration details");
    const files = find("mig-file");
    files.selectedIndex = [...files.options].findIndex(option => option.text.startsWith("web/models.d.ts"));
    if (files.selectedIndex < 0) throw Error("Missing UC model export");
    files.dispatchEvent(new Event("change"));
    if (!find("mig-details").textContent.includes("UC wire models v1") ||
        !find("mig-code").textContent.includes("keys: Array<Int>") ||
        !find("mig-code").textContent.includes("items: Array<Product>")) throw Error("Lost UC wire types");
    const manifest = [...files.options].findIndex(option => option.text.startsWith("requirements.txt"));
    if (manifest < 0 || !find("mig-overview").textContent.includes("Dependency declarations  2")) {
      throw Error("Missing declared dependency summary");
    }
    files.selectedIndex = manifest;
    files.dispatchEvent(new Event("change"));
    if (!find("mig-details").textContent.includes("fastapi>=0.100") ||
        !find("mig-details").textContent.includes("Review manually")) throw Error("Missing requirement details");
    files.selectedIndex = [...files.options].findIndex(option => option.text.startsWith("web/package.json"));
    if (files.selectedIndex < 0 || !find("mig-overview").textContent.includes("declared frameworks  React")) {
      throw Error("Missing frontend dependency summary");
    }
    files.dispatchEvent(new Event("change"));
    if (!find("mig-details").textContent.includes("react ^19.0.0 · runtime")) throw Error("Missing frontend package");
    files.selectedIndex = [...files.options].findIndex(option => option.text.startsWith("web/types.ts"));
    if (files.selectedIndex < 0) throw Error("TypeScript schema missing");
    files.dispatchEvent(new Event("change"));
    if (!find("mig-details").textContent.includes("interface Label") ||
        !find("mig-details").textContent.includes("immutable") ||
        !find("mig-code").textContent.includes("score: Float")) throw Error("TypeScript preview missing");
    files.selectedIndex = [...files.options].findIndex(option => option.text.startsWith("web/card.ts"));
    if (files.selectedIndex < 0) throw Error("TypeScript importer missing");
    files.dispatchEvent(new Event("change"));
    if (!find("mig-details").textContent.includes("Label as Title → web/types.ts:1") ||
        !find("mig-code").textContent.includes("title: Label")) throw Error("Missing type import mapping");
    if (find("mig-code").textContent.includes("export fn")) throw Error("Unexpected functions in models mode");
    find("mig-mode").value = "source";
    find("mig-mode").dispatchEvent(new Event("change"));
    files.selectedIndex = [...files.options].findIndex(option => option.text.startsWith("web/page.ts"));
    if (files.selectedIndex < 0) throw Error("Missing wire consumer");
    files.dispatchEvent(new Event("change"));
    if (!find("mig-details").textContent.includes("UcModel_ProductPage as Page → web/models.d.ts:") ||
        !find("mig-details").textContent.includes("UC model ProductPage") ||
        !find("mig-details").textContent.includes("array index needs a length guard") ||
        !find("mig-code").textContent.includes("ucWireDecimal(page.keys[0])") ||
        !find("mig-code").textContent.includes("ucWireDecimal(page.keys[ucArrayIndex(i)])") ||
        !find("mig-code").textContent.includes("ucWireDecimal(page.keys[length(page.keys) - 1])") ||
        find("mig-code").textContent.includes("fn unsafeKey") ||
        !find("mig-code").textContent.includes("cursorText(page: ProductPage) -> String") ||
        !find("mig-code").textContent.includes("ucWireDecimal(page.cursor)")) throw Error("Missing wire consumer mapping");
    files.selectedIndex = [...files.options].findIndex(option => option.text.startsWith("web/display.ts"));
    if (files.selectedIndex < 0) throw Error("TypeScript function missing");
    files.dispatchEvent(new Event("change"));
    if (!find("mig-details").textContent.includes("function caption") ||
        !find("mig-details").textContent.includes("finite numbers") ||
        !find("mig-details").textContent.includes("L3 → show → visible · web/score.ts:1") ||
        !find("mig-code").textContent.includes("visible(item.title.score)") ||
        !find("mig-code").textContent.includes("export fn caption(item: Card) -> String") ||
        !find("mig-code").textContent.includes("return item.title.caption;") ||
        !find("mig-code").textContent.includes("export fn ready") ||
        !find("mig-code").textContent.includes("return positive(count);") ||
        find("mig-code").textContent.includes("fn items")) throw Error("Wrong function selection");
    find("mig-parent").value = source;
    find("mig-create").click();
    await until("original folder protected", () => find("mig-error").textContent.includes("outside"));
    find("mig-parent").value = root;
    find("mig-create").click();
    await until("imported schema", () => { check(); return !find("migration") && view()?.state.doc.toString().includes("model Item"); });
    const previous = lastBuild();
    find("build-project").click();
    await until("import generation", () => lastBuild() !== previous);
    await report(stage);
    await close();
    return;
  }
  if (stage === "flask-catalog") {
    await checkProjectSearch(view, initial, saved);
    if (import.meta.env.UC_PREVIEW_CATALOG) await checkRenameRestoration(view);
  }
  if (stage === "flask-catalog" || stage === "fastapi-catalog") {
    const find = selector => document.querySelector(selector);
    const setLanguage = code => {
      const field = find("#ui-language");
      field.value = code;
      field.dispatchEvent(new Event("change"));
      if (document.documentElement.lang !== code || localStorage.getItem("ucs.locale.v1") !== code)
        throw Error("Language setting not retained");
    };
    const optIn = stage === "flask-catalog" && import.meta.env.UC_PREVIEW_CATALOG;
    if (optIn) setLanguage("de");
    find("#new-project").click();
    if (optIn && (find("#create-submit").textContent !== "Projekt erstellen" ||
        find("#new-generation").selectedOptions[0].textContent !== "Manuell" ||
        find("#save-file").getAttribute("aria-label") !== "Quelldatei speichern"))
      throw Error("German project wizard and accessibility labels");
    if (find("#new-generation").value !== "manual" || find("#new-git").checked) throw Error("Unsafe project defaults");
    if (optIn) {
      find("#new-generation").value = "2000";
      find("#new-git").click();
    }
    find("#new-name").value = stage;
    find("#new-framework").value = stage;
    find("#new-framework").dispatchEvent(new Event("change"));
    if (!find("#framework-note").textContent.includes("CATALOG.md") ||
        !find("#new-target").disabled || !find("#new-split-mode").disabled) throw Error("Catalog template unavailable");
    chooseFixtureFolder();
    find("#create-submit").click();
    await until("catalog source", () => view()?.state.doc.toString().includes("model Product") &&
      !view().state.readOnly && !find("#build-project").disabled && !find("#git-refresh").disabled);
    const wizardPrefs = JSON.parse(localStorage.getItem("uc-studio:auto-generate:" + find("#project-root").textContent));
    if (wizardPrefs?.enabled !== optIn || wizardPrefs.debounceMs !== (optIn ? 2000 : 1000) ||
        find("#auto-generate").checked !== optIn || Number(find("#auto-generate-debounce").value) !== wizardPrefs.debounceMs ||
        find("#git-init").disabled !== optIn) throw Error("Wizard settings mismatch " + JSON.stringify({ wizardPrefs, optIn, enabled:find("#auto-generate").checked, delay:find("#auto-generate-debounce").value, git:find("#git-init").disabled, summary:find("#git-summary").textContent }));
    if (optIn) find("#auto-generate").click();
    if (optIn) {
      const editor = view();
      const before = editor.state.doc;
      editor.dispatch({changes:{from:0,insert:"// preview\n"}, selection:{anchor:3}});
      const dirty = editor.state.doc;
      const history = undoDepth(editor.state);
      const changeTheme = (name, size) => {
        find("#appearance-button").click();
        const form = find("#appearance form");
        form.elements.namedItem("theme").value = name;
        form.elements.namedItem("size").value = String(size);
        form.dispatchEvent(new Event("input"));
        if (document.documentElement.dataset.theme !== name ||
            getComputedStyle(editor.contentDOM).fontSize !== size + "px") throw Error("Theme preview failed: " + name);
      };
      if (find("#dirty-indicator").textContent !== "Ungespeichert" ||
          find("#project-name").textContent !== stage) throw Error("German source state");
      find("#command-palette").click();
      const languageQuery = find("#command-palette-query");
      for (const search of ["Darstellung", "Appearance"]) {
        languageQuery.value = search;
        languageQuery.dispatchEvent(new Event("input",{bubbles:true}));
        if (!find("#command-palette-results").textContent.includes("Darstellung…"))
          throw Error("Translated commands missing for " + search);
      }
      find("#command-palette-results .command-option").click();
      await until("German settings", () => find("#appearance-title")?.textContent === "Darstellung");
      find("#appearance [data-cancel]").click();
      await until("close German settings", () => !find("#appearance"));
      find(".file-tab.active .tab-close").click();
      await until("German unsaved prompt", () => find("#close-tab-dialog").open);
      if (!find("#close-tab-note").textContent.includes("ungespeicherte Änderungen") ||
          find("#close-tab-save").textContent !== "Speichern und schließen" ||
          find("#close-tab-discard").textContent !== "Änderungen verwerfen") throw Error("Wrong close prompt");
      find("#close-tab-cancel").click();
      await until("keep unsaved file", () => !find("#close-tab-dialog").open);
      setLanguage("en");
      if (find("#dirty-indicator").textContent !== "Unsaved" || find("#save-file").textContent !== "Save" ||
          editor !== view() || !editor.state.doc.eq(dirty) || editor.state.selection.main.head !== 3 ||
          undoDepth(editor.state) !== history) throw Error("Language switch disturbed editor");
      const normalWidth = window.innerWidth;
      const resizeUI = percent => {
        const control = find('#appearance [name="zoom"]');
        control.value = String(percent);
        control.dispatchEvent(new Event("input",{bubbles:true}));
      };
      const zoomed = () => window.innerWidth <= normalWidth * 0.53 && find(".app-shell.compact");
      find("#appearance-button").click();
      resizeUI(200);
      await until("200% preview", zoomed);
      const bounds = find("#appearance").getBoundingClientRect();
      if (bounds.left < 0 || bounds.top < 0 || bounds.bottom > innerHeight + 1 || bounds.right > innerWidth + 1)
        throw Error("Zoomed settings outside viewport " + JSON.stringify(bounds));
      find("#appearance [data-cancel]").click();
      await until("cancel interface zoom", () => !find("#appearance") && innerWidth === normalWidth && !find(".app-shell.compact"));
      find("#appearance-button").click();
      resizeUI(200);
      find("#appearance [type=submit]").click();
      await until("save interface zoom", () => !find("#appearance") && zoomed());
      for (const [pane, selector] of Object.entries({files:".explorer", plan:".right-rail", tools:".bottom-dock", editor:".editor-workspace"})) {
        const button = find('[data-pane="' + pane + '"]');
        button.click();
        if (button.getAttribute("aria-pressed") !== "true" || !find(selector).offsetHeight ||
            find(selector).getBoundingClientRect().right > innerWidth + 1) throw Error("Inaccessible pane " + pane);
      }
      find("#appearance-button").click();
      if (find('#appearance [name="zoom"]').value !== "200") throw Error("Zoom preference lost");
      resizeUI(100);
      find("#appearance [type=submit]").click();
      await until("restore interface zoom", () => !find("#appearance") && innerWidth === normalWidth && !find(".app-shell.compact"));
      changeTheme("light",18);
      if (getComputedStyle(editor.dom).backgroundColor !== "rgb(255, 255, 255)") throw Error("Light editor surface");
      find("#appearance [type=submit]").click();
      await until("save appearance", () => !find("#appearance"));
      changeTheme("contrast",20);
      find("#appearance [data-cancel]").click();
      await until("cancel appearance", () => !find("#appearance"));
      if (document.documentElement.dataset.theme !== "light" || getComputedStyle(editor.contentDOM).fontSize !== "18px" ||
          editor !== view() || !editor.state.doc.eq(dirty) || editor.state.selection.main.head !== 3 ||
          undoDepth(editor.state) !== history) throw Error("Appearance changed editing state");
      editor.contentDOM.dispatchEvent(new KeyboardEvent("keydown",{key:"+",ctrlKey:true,bubbles:true,cancelable:true}));
      if (getComputedStyle(editor.contentDOM).fontSize !== "19px") throw Error("Editor zoom");
      changeTheme("dark",15);
      find("#appearance [data-reset]").click();
      find("#appearance [type=submit]").click();
      await until("restore defaults", () => !find("#appearance"));
      if (!undo(editor) || !editor.state.doc.eq(before)) throw Error("Undo after appearance");
      await until("clean after theme test", () => !find('[data-reverse="lint"]').disabled);
      find('[data-reverse="lint"]').click();
      const manifest = find("#linters textarea");
      manifest.value = JSON.stringify({
        id:"preview-catalog", api:1, version:"1.0.0", description:"Catalog review", documentation:"Review Product models.",
        capabilities:["lint"], permissions:[], dependencies:[],
        entryPoints:{lint:[{kind:"model-prefix", prefix:"Product", code:"product", message:"Review <model>"}]},
        tests:[{source:"fn main() {}", expect:[]},
          {source:"model Product { id: Int } fn main() {}", expect:["product:Product"]}],
      });
      find("#linters [data-test]").click();
      await until("extension tests", () => !find("#linters [data-install]").disabled && !find("#linters").inert);
      find("#linters [data-install]").click();
      const run = () => find('#linters [data-run="preview-catalog"]');
      await until("installed linter", () => run() && !find("#linters").inert);
      run().click();
      const result = () => find("#linters [data-results] button");
      await until("catalog lint", () => result() && !find("#linters").inert);
      if (!result().textContent.includes("Review <model>") || result().querySelector("model")) throw Error("Unexpected lint output");
      const line = Number(result().textContent.split(":")[1]);
      result().click();
      await until("finding navigation", () => !find("#linters") &&
        view().state.doc.lineAt(view().state.selection.main.head).number === line);
      find('[data-reverse="lint"]').click();
      run().nextElementSibling.click();
      await until("disabled extension", () => run().disabled && !find("#linters").inert);
      for (let i = 0; i < 2; i++) {
        run().parentElement.lastElementChild.click();
        await until("remove extension", () => !find("#linters").inert);
      }
      if (run()) throw Error("Extension still installed");
      find("#linters [data-close]").click();
      await until("extension dialog closed", () => !find("#linters"));
    }
    find('[data-reverse="models"]').click();
    await until("model declarations", () => find("#client-dialog").open && !find("#client-check").disabled);
    if (find("#client-path").value !== "models.d.ts" || find("#client-create").disabled ||
        !find("#client-code").textContent.includes('readonly "items": ReadonlyArray<UcModel_Product>;')) {
      throw Error("Unexpected TypeScript model preview " + find("#client-status").textContent);
    }
    find("#client-create").click();
    await until("model declaration export", () => !find("#client-dialog").open && !view().state.readOnly);
    find('[data-reverse="models"]').click();
    await until("model declaration comparison", () => find("#client-dialog").open && !find("#client-check").disabled);
    if (!find("#client-create").disabled || !find("#client-status").textContent.includes("matches the saved UC models")) {
      throw Error("Expected current model declarations");
    }
    find("#client-close").click();
    const previous = lastBuild();
    find("#build-project").click();
    await until("catalog generation", () => lastBuild() !== previous);
    if (lastBuild().severity === "error") throw Error(lastBuild().message);
    find('.dock-tab[data-panel="architecture"]').click();
    const mode = find("#graph-mode");
    mode.value = "models";
    mode.dispatchEvent(new Event("change"));
    const diagram = () => find("#architecture-panel svg");
    const items = () => find('g[aria-label="Open ProductPage.items in src/main.uc"]');
    await until("typed model diagram", items);
    if (!diagram().textContent.includes("0..*") || !diagram().textContent.includes("Array<Product>")) {
      throw Error("Missing product array relationship");
    }
    const filter = find("#architecture-panel input");
    filter.value = "ProductPage.items";
    filter.dispatchEvent(new Event("input"));
    if (diagram().querySelectorAll("g").length !== 3) throw Error("Unexpected model filter");
    for (const format of ["svg", "png"]) {
      const blob = await graphBlob(diagram(), format);
      if (blob.size < 100 || !blob.type.startsWith("image/")) throw Error("Empty " + format);
    }
    items().dispatchEvent(new KeyboardEvent("keydown", {key:"Enter"}));
    await until("field navigation", () => {
      const {doc, selection} = view().state;
      return doc.lineAt(selection.main.head).text.includes("items: Array<Product>");
    });
    filter.value = "POST /api/products/update";
    mode.value = "routes";
    mode.dispatchEvent(new Event("change"));
    const edit = () => find('g[aria-label="Open ProductEdit in src/main.uc"]');
    await until("typed API diagram", edit);
    if (!diagram().textContent.includes("May write DB") || !diagram().textContent.includes("fn update_product") ||
        diagram().querySelectorAll("g").length !== 4) throw Error("Incorrect API bindings");
    for (const format of ["svg", "png"]) {
      const blob = await graphBlob(diagram(), format);
      if (blob.size < 100 || !blob.type.startsWith("image/")) throw Error("Empty API " + format);
    }
    const at = text => view().state.doc.lineAt(view().state.selection.main.head).text.includes(text);
    edit().dispatchEvent(new KeyboardEvent("keydown", {key:"Enter"}));
    await until("request model navigation", () => at("model ProductEdit"));
    find('g[aria-label="Open update_product in src/main.uc"]').dispatchEvent(new MouseEvent("click"));
    await until("API handler navigation", () => at("fn update_product"));
    find('g[aria-label="Open Product in src/main.uc"]').dispatchEvent(new MouseEvent("click"));
    await until("response model navigation", () => at("model Product {"));
    filter.value = "Reads DB";
    filter.dispatchEvent(new Event("input"));
    if (!diagram().textContent.includes("/api/products/page") || diagram().textContent.includes("/api/products/update")) {
      throw Error("Read-only POST filter failed");
    }
    filter.value = "uc_array_7_Product_tags";
    mode.value = "sqlite";
    mode.dispatchEvent(new Event("change"));
    const position = () => find('g[aria-label="Open uc_array_7_Product_tags.uc$position in src/main.uc"]');
    await until("physical array table", position);
    for (const label of ["PK1", "PK2", "ON DELETE CASCADE", "uc_model_Product.uc$key", "uc$value", "TEXT"]) {
      if (!diagram().textContent.includes(label)) throw Error("Missing SQLite detail " + label);
    }
    for (const format of ["svg", "png"]) {
      const blob = await graphBlob(diagram(), format);
      if (blob.size < 100 || !blob.type.startsWith("image/")) throw Error("Empty SQLite " + format);
    }
    position().dispatchEvent(new KeyboardEvent("keydown", {key:"Enter"}));
    await until("array field navigation", () => at("tags: Array<String>"));
    find('g[aria-label="Open uc_model_Product in src/main.uc"]').dispatchEvent(new MouseEvent("click"));
    await until("SQLite owner navigation", () => at("model Product {"));
    const original = view().state.doc.toString();
    if (find("#auto-generate").checked) find("#auto-generate").click();
    filter.value = "";
    mode.value = "models";
    mode.dispatchEvent(new Event("change"));
    const editButton = () => find('[data-act="edit-model"]');
    const set = (id, value) => {
      find("#model-"+id).value = value;
      find("#model-"+id).dispatchEvent(new Event("input",{bubbles:true}));
    };
    editButton().click();
    await until("model editor", () => find("#model-dialog[open]"));
    set("owner", "ProductPage");
    set("field", "extra");
    find("#model-apply").click();
    await until("invalidated constructor rejected", () => !find("#model-apply")?.disabled &&
      find("#model-error")?.textContent.includes("UC2"));
    if (view().state.doc.toString() !== original) throw Error("Rejected diagram edit changed source");
    find("#model-update").click();
    set("initial",JSON.stringify("guest"));
    find("#model-apply").click();
    const extra = () => find('g[aria-label="Open ProductPage.extra in src/main.uc"]');
    await until("constructor repair", () => !find("#model-dialog") && extra() && !editButton().disabled);
    const repaired = view().state.doc.toString();
    if (!repaired.includes('ProductPage(items, keys, true, last, "guest")') ||
        !repaired.includes('ProductPage(items, keys, false, 0, "guest")') ||
        await saved() !== original || !undo(view()) || view().state.doc.toString() !== original) {
      throw Error("Constructor update or undo failed");
    }
    await until("constructor undo", () => !editButton().disabled && !extra() &&
      find('g[aria-label="Open ProductPage.items in src/main.uc"]'));
    editButton().click();
    await until("model editor", () => find("#model-dialog[open]"));
    set("owner", "");
    set("name", "Order");
    set("field", "items");
    set("type", "Product");
    find("#model-many").click();
    find("#model-apply").click();
    await until("new model draft", () => !find("#model-dialog") && view().state.doc.toString().includes("items: Array<Product>") &&
      find('g[aria-label="Open Order.items in src/main.uc"]') && !editButton().disabled);
    const added = view().state.doc.toString();
    if (await saved() !== original || !added.includes("model Order {\n    items: Array<Product>")) throw Error("Unexpected model draft");
    editButton().click();
    await until("model editor", () => find("#model-dialog[open]"));
    set("owner", "Order");
    set("field", "quantity");
    set("type", "Int");
    find("#model-apply").click();
    await until("new field draft", () => !find("#model-dialog") && find('g[aria-label="Open Order.quantity in src/main.uc"]'));
    if (await saved() !== original || !undo(view()) || view().state.doc.toString() !== added ||
        !undo(view()) || view().state.doc.toString() !== original) throw Error("Model history is not atomic");
    if (!find("#save-file").disabled) throw Error("Model undo retained a phantom draft");
    await until("clean model source", () => find("#save-file").disabled && !view().state.readOnly);
    if (stage === "flask-catalog" && import.meta.env.UC_PREVIEW_CATALOG) await checkRecentProjects(view,id,original);
    if (stage === "flask-catalog") localStorage.setItem(id, "fastapi-catalog");
    else if (import.meta.env.UC_PREVIEW_PYTHON) localStorage.setItem(id, "migration");
    await report(stage);
    await close();
    return;
  }
  if (stage === "flask" || stage === "fastapi") {
    const label = stage === "flask" ? "Flask" : "FastAPI";
    const find = selector => document.querySelector(selector);
    find("#new-project").click();
    find("#new-name").value = stage + "-api";
    find("#new-framework").value = stage;
    find("#new-framework").dispatchEvent(new Event("change"));
    chooseFixtureFolder();
    find("#create-submit").click();
    await until(label + " project ready", () => find("#footer-target").textContent.includes(label) &&
      view()?.state.doc.toString().includes("fn greet(") && !view().state.readOnly);
    const original = await saved();
    if (find("#side-preview").hidden) find("#split-live").click();
    const clientPreview = async () => {
      find('[data-reverse="client"]').click();
      await until("TypeScript preview", () => find("#client-dialog").open && !find("#client-check").disabled);
    };
    const exportClient = async () => {
      if (find("#client-create").disabled) throw Error(find("#client-status").textContent);
      find("#client-create").click();
      await until("TypeScript export", () => !find("#client-dialog").open && !view().state.readOnly);
    };
    const previewSpec = async () => {
      find('[data-reverse="openapi"]').click();
      await until("OpenAPI preview", () => find("#client-dialog").open && !find("#client-check").disabled);
      if (find("#client-path").value !== "openapi.json") throw Error("Wrong API filename");
      const spec = JSON.parse(find("#client-code").textContent);
      if (spec.openapi !== "3.1.0") throw Error("Missing OpenAPI version");
      return spec.paths;
    };
    if (!(await previewSpec())["/api/status"]) throw Error("Missing status route");
    await exportClient();
    await clientPreview();
    if (!find("#client-code").textContent.includes("/api/status")) throw Error(find("#client-status").textContent);
    find("#client-close").click();
    await clientPreview();
    await exportClient();
    await clientPreview();
    if (!find("#client-status").textContent.includes("matches") || !find("#client-create").disabled) {
      throw Error("Expected existing client to match");
    }
    find("#client-close").click();
    const replace = insert => view().dispatch({changes:{from:0,to:view().state.doc.length,insert},userEvent:"input.type"});
    const modelDraft = "model Request { visitors: Array<Visitor> }\nmodel Visitor { name: String }\n\n" +
      original.replace('"Hello, " + name', '"Hello, " + Request([Visitor(name)]).visitors[0].name');
    replace(modelDraft.replace(".visitors[0].name", ".visitors[0].missing"));
    await until("model field diagnostic", () => !find("#preview-warning").hidden &&
      find("#preview-warning").textContent.includes("UC2095"));
    const comparison = modelDraft.replace('return "Hello, "', 'assert(([Visitor(name)] == [Visitor(name)]) == true);\n    return "Hello, "');
    replace(comparison.replace("== [Visitor(name)]", "== Visitor(name)"));
    await until("model comparison mismatch", () => !find("#preview-warning").hidden &&
      find("#preview-warning").textContent.includes("UC2050"));
    replace(comparison);
    await until("model field projection", () => find("#preview-warning").hidden &&
      EditorView.findFromDOM(find("#side-code .cm-content"))?.state.doc.toString().includes(",))[0], 0))[0]"));
    if (await saved() !== original) throw Error("Model draft written before Generate");
    replace(comparison + '\n@api("/api/visitors") fn visitors() -> Array<Visitor> { return [Visitor("maple")]; }\n');
    await until("structured route preview", () => find("#preview-warning").hidden &&
      EditorView.findFromDOM(find("#side-code .cm-content"))?.state.doc.toString().includes("_uc_wire_handler("));
    if (await saved() !== original) throw Error("Structured API draft written before Generate");
    const postDraft = modelDraft + '\n@post("/api/submit") fn submit(body: Visitor) -> Visitor { return body; }\n';
    replace(postDraft.replace("body: Visitor", "body: String"));
    await until("POST body diagnostic", () => !find("#preview-warning").hidden &&
      find("#preview-warning").textContent.includes("UC2083"));
    replace(postDraft);
    await until("POST preview", () => find("#preview-warning").hidden &&
      EditorView.findFromDOM(find("#side-code .cm-content"))?.state.doc.toString().includes("_uc_post_routes = ("));
    if (await saved() !== original) throw Error("POST draft saved without Generate");
    replace(original.replaceAll("greet(", "renamed("));
    await until("missing route diagnostic", () => !find("#preview-warning").hidden &&
      find("#preview-warning").textContent.includes("UC4001"));
    if (await saved() !== original) throw Error("Invalid " + label + " draft written");
    replace(original.replace("/api/status", "/api/greeting"));
    await until("duplicate API path", () => !find("#preview-warning").hidden &&
      find("#preview-warning").textContent.includes("UC2081"));
    if (!find('[data-reverse="client"]').disabled) throw Error("Client export enabled during unsaved edits");
    if (!find('[data-reverse="sqlite"]').disabled) throw Error("SQLite export enabled during unsaved edits");
    replace('model Visitor { name: String; tags: Array<String> }\n\n' +
      original.replace("Hello, ", "Welcome, ").replace("/api/status", "/api/health"));
    await until("fixed " + label + " preview", () => find("#preview-warning").hidden &&
      EditorView.findFromDOM(find("#side-code .cm-content"))?.state.doc.toString().includes("/api/health"));
    const previous = lastBuild();
    find("#build-project").click();
    await until(label + " generation", () => lastBuild() !== previous && !view().state.readOnly);
    if (lastBuild().severity === "error" || !(await saved()).includes("Welcome, ")) throw Error(label + " write failed");
    const updated = await saved();
    for (const exists of [false, true]) {
      find('[data-reverse="sqlite"]').click();
      await until("SQLite preview", () => find("#client-dialog").open && !find("#client-check").disabled);
      if (find("#client-path").value !== "schema.sql" ||
          !find("#client-code").textContent.includes('CREATE TABLE "uc_model_Visitor"') ||
          find("#client-create").disabled !== exists) throw Error(find("#client-status").textContent);
      if (exists) {
        if (!find("#client-status").textContent.includes("matches")) throw Error("Expected matching SQLite file");
        find("#client-close").click();
      } else await exportClient();
    }
    find('[data-reverse="sqlite-python"]').click();
    await until("Python SQLite preview", () => find("#client-dialog").open && !find("#client-check").disabled);
    if (find("#client-path").value !== "uc_db.py" ||
        !find("#client-code").textContent.includes("def insert(db, model, value)") ||
        find("#client-create").disabled) throw Error(find("#client-status").textContent);
    await exportClient();
    const spec = await previewSpec();
    if (!spec["/api/health"] || spec["/api/status"] || find("#client-compare").hidden ||
        !find("#client-create").disabled) throw Error("Stale OpenAPI export");
    find("#client-compare").click();
    await until("OpenAPI comparison", () => find("#compare-dialog").open);
    if (find("#compare-path").textContent !== "openapi.json") throw Error("Wrong comparison file");
    find("#compare-close").click();
    await until("OpenAPI diff closed", () => !find("#compare-dialog").open);
    find("#client-close").click();
    await clientPreview();
    if (!find("#client-code").textContent.includes("/api/health") || !find("#client-create").disabled ||
        find("#client-compare").hidden) throw Error("Missing client change");
    find("#client-compare").click();
    await until("client diff", () => find("#compare-dialog").open);
    if (find("#compare-path").textContent !== "client.ts" || !find("#compare-restore").hidden) throw Error("Unsafe client diff");
    find("#compare-close").click();
    await until("client diff closed", () => !find("#compare-dialog").open);
    find("#client-path").value = "client.next.ts";
    find("#client-path").dispatchEvent(new Event("input"));
    if (!find("#client-create").disabled || find("#client-code").textContent) throw Error("Stale export enabled");
    find("#client-check").click();
    await until("new client preview", () => !find("#client-check").disabled);
    await exportClient();
    find('[data-reverse="adapter"]').click();
    await until("route adapter check", () => find("#reverse-dialog").open);
    if (!find("#reverse-status").textContent.includes("already current") ||
        !find("#reverse-apply").disabled || find("#reverse-changes").children.length) {
      throw Error("Current route adapter offered a write");
    }
    find("#reverse-dialog .close-button").click();
    await until("closed route adapter check", () => !find("#reverse-dialog").open);
    const openSwitch = async () => {
      find('[data-reverse="framework"]').click();
      await until("framework preview", () => find("#reverse-dialog").open);
      const rows = [...document.querySelectorAll("#reverse-changes .agent-change")];
      if (rows.length !== 5 || !find("#reverse-apply").disabled) throw Error("Unexpected review " + find("#reverse-status").textContent);
      return rows;
    };
    await openSwitch();
    find("#reverse-dialog .close-button").click();
    await until("cancelled framework review", () => !find("#reverse-dialog").open);
    if (!find("#footer-target").textContent.includes(label)) throw Error("Cancel switched framework");
    const rows = await openSwitch();
    for (const row of rows) {
      const box = row.querySelector("input");
      if (!box.disabled || !find("#reverse-apply").disabled) throw Error("Accepted without comparison");
      row.querySelector("button").click();
      await until("framework diff", () => find("#compare-dialog").open);
      if (!find("#compare-right").textContent.startsWith("Proposed ") || !find("#compare-restore").hidden) throw Error("Wrong template diff");
      find("#compare-close").click();
      box.click();
    }
    if (find("#reverse-apply").disabled) throw Error("Missing acceptance");
    find("#reverse-apply").click();
    const next = stage === "flask" ? "FastAPI" : "Flask";
    await until("switched to " + next, () => find("#footer-target").textContent.includes(next) && !view().state.readOnly);
    if (await saved() !== updated || view().state.doc.toString() !== updated) throw Error("Switch changed source");
    localStorage.setItem(id, stage === "flask" ? "fastapi" : "flask-catalog");
    await report(stage);
    await close();
    return;
  }
  if (stage === "testHistory") {
    localStorage.setItem(id, "flask");
    const find = selector => document.querySelector(selector);
    find('[data-panel="tests"]').click();
    find("#test-history").click();
    const rows = find("#past-runs").children;
    if (!find("#test-history-dialog").open || rows.length !== 5) throw Error("Missing test history after restart");
    if (!rows[0].textContent.includes("Cancelled · draft") ||
        !rows[0].textContent.includes("1 passed · 1 failed · 2 unfinished") ||
        !find("#past-cases").textContent.includes("slowUnfinished")) throw Error("Wrong cancelled run");
    rows[4].click();
    if (!find("#past-cases").textContent.includes("check_leafPassed") ||
        find("#past-cases").textContent.includes("tested 🌿")) throw Error("Wrong earlier run");
    const original = window.confirm;
    try {
      window.confirm = () => false;
      find("#clear-test-history").click();
      if (rows.length !== 5) throw Error("History cleared without confirmation");
      window.confirm = message => message.includes("this project");
      find("#clear-test-history").click();
      find("#close-test-history").click();
      find("#test-history").click();
      if (rows.length || !find("#clear-test-history").disabled) throw Error("History still present");
      find("#close-test-history").click();
    } finally { window.confirm = original; }
    // Debug main with no @test declaration. Close while the interpreter is
    // executing an unsaved loop, then let the host verify the PID is gone.
    const draft = [
      "fn main() {",
      "    leaf_debug(1);",
      "    leaf_debug(2);",
      "    while (true) { let running = 1; }",
      "}",
      "fn leaf_debug(value: Int) {",
      "    let twice = value + value;",
      "    assert(twice > 0);",
      "}",
    ].join("\n");
    view().dispatch({changes:{from:0,to:view().state.doc.length,insert:draft}, userEvent:"input.type"});
    await until("debug main available", () => !find("#test-controls").hidden &&
      !find("#debug-start").hidden && find("#test-status").textContent.includes("No tests"));
    const tool = find("#test-tool");
    const python = [...tool.options].find(item => /[\\/]python\.exe$/i.test(item.value));
    tool.value = python.value;
    try {
      window.confirm = message => message.includes("Debug main (python)") && message.includes(python.value);
      find("#debug-start").click();
    } finally { window.confirm = original; }
    await until("debug main entry", () => find("#debug-code mark")?.textContent === "leaf_debug");
    const pid = find("#debug-dialog").dataset.pid;
    if (!/^[1-9]\d*$/.test(pid)) throw Error("Missing adapter process ID");
    find("#debug-condition").value = "value == 2";
    const bp = find('#debug-code [aria-label="Breakpoint line 8"]');
    bp.click();
    await until("verified conditional breakpoint", () => bp.getAttribute("aria-pressed") === "true");
    find('[data-debug="continue"]').click();
    await until("breakpoint in helper", () => find("#debug-state").textContent.includes("breakpoint") &&
      find("#debug-code mark")?.textContent === "assert" && find("#debug-locals").textContent.includes("twice = 4"));
    find("#debug-watch input").value = "twice";
    find("#debug-watch").requestSubmit();
    await until("helper watch", () => find("#debug-value").textContent === "twice = 4");
    find("#debug-stack button:nth-child(2)").click();
    await until("caller frame", () => find("#debug-position").textContent === "3:5" &&
      find("#debug-code mark")?.textContent === "leaf_debug" && find("#debug-value").textContent.includes("unavailable"));
    const picker = find("#debug-file");
    picker.selectedIndex = picker.options.length - 1;
    picker.dispatchEvent(new Event("change"));
    await until("generated Python snapshot", () => find("#debug-code").textContent.includes("def _uc_fn_"));
    if (!find("#debug-code div button").disabled) throw Error("Offered a Python breakpoint");
    find('[data-debug="continue"]').click();
    await until("running loop before quit", () => find("#debug-state").dataset.phase === "running");
    find("#debug-pause").click();
    await until("paused in loop", () => find("#debug-state").textContent.includes("pause") &&
      find("#debug-position").textContent.startsWith("4:"));
    find('[data-debug="continue"]').click();
    await report("debug-pid " + pid);
    const quit = new KeyboardEvent("keydown", {key:"q",ctrlKey:true,bubbles:true,cancelable:true});
    find("#debug-dialog").dispatchEvent(quit);
    await until("discard debug draft on quit", () => dialog.open && !find("#debug-dialog"));
    if (!quit.defaultPrevented || await saved() !== initial) throw Error("Debug exit changed the project");
    await report(stage);
    find("#unsaved-workspace-discard").click();
    return;
  }
  if (stage === "testsPanel") {
    const find = selector => document.querySelector(selector);
    const text = initial + '\n@test fn check_leaf() { print("tested 🌿"); assert([1, 2] == [1, 2]); assert([] != ["🌿"]); assert(true); }\n@target(rust) @test fn other() {}\n';
    view().dispatch({changes:{from:0,to:view().state.doc.length,insert:text}, userEvent:"input.type"});
    find('[data-panel="tests"]').click();
    await until("test discovery", () => find("#test-status").textContent.includes("1 discovered"));
    const filter = find("#test-filter");
    filter.value = "other";
    filter.dispatchEvent(new Event("input"));
    if (find("#test-rows button")) throw Error("Found inactive test");
    filter.value = "leaf";
    filter.dispatchEvent(new Event("input"));
    find("#test-rows button").click();
    await until("test navigation", () => view().state.selection.main.head === text.indexOf("check_leaf"));
    find('#test-rows [aria-label="Preview check_leaf"]').click();
    await until("standalone test preview", () => find("#test-program").textContent.trim().endsWith("_check_leaf()"));
    if (await saved() !== initial) throw Error("Test discovery wrote the draft");
    const result = () => find("#test-result").textContent;
    const originalConfirm = window.confirm;
    const selectPython = async () => {
      await until("test executable", () => !find("#test-controls").hidden);
      const tool = find("#test-tool");
      const option = [...tool.options].find(item => /[\\/]python\.exe$/i.test(item.value));
      if (!option) throw Error("Python executable missing");
      tool.value = option.value;
      window.confirm = message => message.includes("check_leaf (python)") && message.includes(option.value);
    };
    const changeBody = async body => {
      const edited = text.replace("assert(true);", body);
      view().dispatch({changes:{from:0,to:view().state.doc.length,insert:edited}, userEvent:"input.type"});
      await until("refreshed test", () => find('#test-rows [aria-label="Preview check_leaf"]'));
      find('#test-rows [aria-label="Preview check_leaf"]').click();
      await selectPython();
    };
    try {
      await selectPython();
      const approve = window.confirm;
      window.confirm = () => false;
      find("#debug-start").click();
      if (find("#debug-dialog")) throw Error("Debugger started without approval");
      find("#test-run").click();
      if (result() || find("#test-run").disabled) throw Error("Test started without approval");
      window.confirm = approve;
      find("#debug-start").click();
      const debugPaused = () => find("#debug-state")?.dataset.phase === "stopped" && find("#debug-stack button");
      await until("Python debug entry", debugPaused);
      await until("debug source snapshot", () => find("#debug-code .debug-current")?.textContent.includes("tested 🌿") &&
        find("#debug-code mark")?.textContent === "print");
      if (!find("#debug-stack button").textContent.includes("check_leaf")) throw Error("Unexpected debug entry");
      find('[data-debug="next"]').click();
      await until("Python debug step", () => debugPaused() && find("#debug-output").textContent.includes("tested 🌿") &&
        find("#debug-code mark")?.textContent === "assert");
      find('[data-debug="continue"]').click();
      await until("Python debug exit", () => find("#debug-state").textContent === "Exited · 0");
      find("#debug-close").click();
      await until("closed Python debug dialog", () => !find("#debug-dialog"));
      if (await saved() !== initial) throw Error("Debugger wrote the draft");
      find("#test-run").click();
      await until("passing test", () => result().startsWith("Passed") && result().includes("tested 🌿"));
      if (!find("#test-origin").hidden) throw Error("Passing test offered a failure location");
      if (result().includes("Hello from UC")) throw Error("Application ran instead of selected test");
      await changeBody('assert(false, "expected");');
      find("#test-run").click();
      await until("failing test", () => result().startsWith("Failed") && result().includes("UC assertion failed: expected"));
      const jumpToFailure = async () => {
        const jump = find("#test-origin");
        if (jump.hidden || !jump.textContent.includes("src/main.uc:")) throw Error("Missing assertion location");
        jump.click();
        await until("exact assertion jump", () => view().state.selection.main.head === view().state.doc.toString().indexOf("assert(false"));
      };
      await jumpToFailure();
      await changeBody("while (true) {}");
      find("#debug-start").click();
      await until("loop debug entry", debugPaused);
      find('[data-debug="continue"]').click();
      await until("loop running", () => find("#debug-state").dataset.phase === "running");
      find("#debug-stop").click();
      await until("loop stopped", () => find("#debug-state").textContent === "Stopped");
      find("#debug-close").click();
      await until("loop debugger closed", () => !find("#debug-dialog"));
      find("#test-run").click();
      await until("running test", () => !find("#test-stop").hidden);
      await new Promise(resolve => setTimeout(resolve, 400));
      find("#test-stop").click();
      await until("cancel running test", () => result().startsWith("Cancelled") && !find("#test-run").disabled);
      const suite = text.replace("assert(true);", 'assert(false, "batch failure");') +
        '\n@test fn leaf_second() { print("batch passed"); }\n@test fn slow() { while (true) {} }\n@test fn last() {}\n';
      view().dispatch({changes:{from:0,to:view().state.doc.length,insert:suite}, userEvent:"input.type"});
      await until("filtered suite", () => find("#test-batch").textContent.includes("(2)") && !find("#test-controls").hidden);
      await selectPython();
      window.confirm = message => message.includes("2 visible tests") && message.includes("leaf_second") && !message.includes("slow");
      find("#test-batch").click();
      await until("batch continues after failure", () => result().startsWith("1 passed · 1 failed"));
      find('[data-result="failed"]').click();
      if (!result().includes("batch failure")) throw Error("Batch error output unavailable");
      await jumpToFailure();
      find('[data-result="passed"]').click();
      if (!find("#test-origin").hidden) throw Error("Stale assertion location after switching results");
      if (!result().includes("batch passed")) throw Error("Batch success output unavailable");
      filter.value = "";
      filter.dispatchEvent(new Event("input"));
      window.confirm = message => message.includes("4 visible tests") && message.includes("slow");
      find("#test-batch").click();
      await until("third test running", () => find("#test-status").textContent.includes("3/4 · slow"));
      find("#test-stop").click();
      await until("cancelled suite", () => result().includes("Cancelled · 1 passed · 1 failed · 2 unfinished"));
      if (document.querySelectorAll("[data-result]").length !== 2) throw Error("Unexpected completed count");
      if (await saved() !== initial) throw Error("Test run wrote the source");
    } finally { window.confirm = originalConfirm; }
    view().dispatch({changes:{from:text.indexOf("check_leaf(")+11, insert:"x: Int"}, userEvent:"input.type"});
    await until("test diagnostic", () => find("#test-status").textContent.includes("UC2077"));
    if (!find("#test-program").hidden || find("#test-rows button")) throw Error("Stale test result");
    await close();
    await until("discard test draft", () => dialog.open);
    localStorage.setItem(id, "testHistory");
    await report(stage);
    find("#unsaved-workspace-discard").click();
    return;
  }
  if (stage === "missingSource") {
    const find = selector => document.querySelector(selector);
    await report("move-main");
    await until("missing copy action", () => !find("#save-copy").hidden);
    find(".file-tab.active .tab-close").click();
    await until("protect clean missing tab", () => find("#close-tab-dialog").open);
    if (!find("#close-tab-save").disabled) throw Error("Ordinary save enabled for missing tab");
    find("#close-tab-cancel").click();
    await close();
    await until("protect missing workspace file", () => dialog.open);
    if (!find("#unsaved-workspace-save").disabled || !find("#unsaved-workspace-files").textContent.includes("src/main.uc · unavailable"))
      throw Error("Missing file not protected");
    find("#unsaved-workspace-cancel").click();
    await until("resume after cancelled close", () => !dialog.open && !view().state.readOnly);
    if (view().state.doc.toString() !== initial) throw Error("Lost last open copy");
    await close();
    await until("explicit discard", () => dialog.open);
    localStorage.setItem(id, "moveDraft");
    await report(stage);
    find("#unsaved-workspace-discard").click();
    return;
  }
  if (stage === "sourceWatch") {
    const find = selector => document.querySelector(selector);
    const disk = find("#review-disk");
    const text = () => view().state.doc.toString();
    const clean = initial.replace("xD imported", "xD reloaded");
    const mine = clean.replace("xD reloaded", "xD mine");
    const external = clean.replace("xD reloaded", "xD external");
    const compareDisk = async () => {
      disk.click();
      await until("compare external UC", () => find("#compare-dialog").open);
      if (find("#compare-right").textContent !== "On disk") throw new Error("Missing disk comparison");
    };
    await report("source-clean");
    await until("clean source notice", () => !disk.hidden && find(".file-tab.active .disk-tab-marker"));
    if (text() !== initial) throw new Error("Clean source replaced without review");
    await compareDisk();
    find("#compare-close").click();
    await until("cancelled review", () => !find("#compare-dialog").open);
    if (disk.hidden || text() !== initial) throw new Error("Cancellation discarded open text");
    await compareDisk();
    const later = clean.replace("xD reloaded", "xD later");
    const replaceDisk = async (expected, contents) => {
      const result = await invoke("save_sources", {edits:[{path:"src/main.uc", expected, contents}]});
      if (!result.project || await saved() !== contents) throw new Error("Unable to stage concurrent edit");
    };
    await replaceDisk(clean, later);
    find("#compare-restore").click();
    await until("stale comparison refusal", () => find("#toast").textContent.includes("Source changed during review"));
    if (text() !== initial || await saved() !== later || disk.hidden) throw new Error("Reload accepted stale review");
    await replaceDisk(later, clean);
    await compareDisk();
    find("#compare-restore").click();
    await until("clean reload", () => disk.hidden && !view().state.readOnly && text() === clean &&
      find("#side-code .cm-content")?.textContent.includes("xD reloaded"));
    view().dispatch({changes:{from:0,to:text().length,insert:mine}});
    await report("source-draft");
    await until("dirty source notice", () => !disk.hidden);
    if (text() !== mine) throw new Error("External edit overwrote draft");
    const auto = find("#auto-generate");
    if (!auto.checked) auto.click();
    view().dispatch({changes:{from:text().length, insert:"// still unsaved\n"}});
    await new Promise(resolve => setTimeout(resolve, 3300));
    if (find("#merge-dialog").open || await saved() !== external) throw new Error("Auto Generate resumed during conflict");
    auto.click();
    await compareDisk();
    find("#compare-restore").click();
    await until("review source merge", () => find("#merge-dialog").open);
    if (!find("#merge-mine").textContent.includes("xD mine") ||
        !find("#merge-disk").textContent.includes("xD external")) throw new Error("Wrong merge inputs");
    find("#merge-use-mine").click();
    find("#merge-apply").click();
    await until("merged draft", () => disk.hidden && !find("#merge-dialog").open);
    if (text() !== mine + "// still unsaved\n" || await saved() !== external) throw new Error("Unexpected write during merge");
    await close();
    await until("discard merged draft", () => dialog.open);
    localStorage.setItem(id, "missingSource");
    await report(stage);
    find("#unsaved-workspace-discard").click();
    return;
  }
  if (stage === "watch") {
    const auto = document.querySelector("#auto-generate");
    if (auto.checked) auto.click();
    const build = document.querySelector("#build-project");
    if (build.disabled || auto.checked) throw new Error("Unexpected initial generation state");
    const originalView = view();
    const draft = initial.replace("xD imported", "draft under review");
    if (draft === initial) throw new Error("Missing watch fixture");
    view().dispatch({changes:{from:0, to:view().state.doc.length, insert:draft}});
    await until("live draft", () => document.querySelector("#side-code .cm-content")?.textContent.includes("draft under review"));
    await report("watch-start");
    const conflict = () => document.querySelector('[data-output="build/main.py"] .plan-status.conflict');
    await until("external output conflict", () => conflict() && build.disabled);
    await report("watch-conflict");
    await until("external restoration", () => !conflict() && !build.disabled);
    if (view() !== originalView || view().state.doc.toString() !== draft || await saved() !== initial ||
        !document.querySelector("#side-code .cm-content")?.textContent.includes("draft under review")) {
      throw new Error("Disk checks replaced a live draft");
    }
    await close();
    await until("discard watch draft", () => dialog.open);
    localStorage.setItem(id, "sourceWatch");
    await report(stage);
    document.querySelector("#unsaved-workspace-discard").click();
    return;
  }
  if (["baseline", "reverse", "reverseUndo", "finish"].includes(stage)) {
    const find = selector => document.querySelector(selector);
    const original = window.confirm;
    window.confirm = text => stage === "baseline" ? text.includes("plaintext") : text.includes("src/main.uc");
    try {
      if (stage === "baseline") {
        find('[data-reverse="baseline"]').click();
        await until("snapshot build", () => lastBuild() && !view().state.readOnly);
        if (lastBuild().severity === "error") throw new Error("Snapshot generation failed");
        localStorage.setItem(id, "reverse");
      } else {
        const apply = find("#reverse-apply");
        const undo = stage === "reverseUndo";
        find(undo ? '[data-reverse="undo"]' : '[data-reverse="preview"]').click();
        await until("reverse preview", () => find("#reverse-dialog").open);
        const accept = find("#reverse-changes input");
        if (!accept?.disabled || !apply.disabled) throw new Error("Unexpected preview " + find("#reverse-status").textContent);
        find("#reverse-changes button").click();
        await until("reverse comparison", () => find("#compare-dialog").open);
        if (!find("#compare-restore").hidden || find("#compare-right").textContent !== (undo ? "Before import" : "Proposed UC")) throw new Error("Wrong diff mode");
        find("#compare-close").click();
        accept.click();
        if (apply.disabled || await saved() !== initial) throw new Error("Review gate failed");
        apply.click();
        const expected = undo ? initial.replace("xD imported", "xD queued") : initial.replace("xD queued", "xD imported");
        if (expected === initial) throw new Error("Missing reverse test input");
        await until("applied UC in editor", () => !view().state.readOnly && view().state.doc.toString() === expected);
        if (await saved() !== expected) throw new Error("Applied source mismatch");
        if (Boolean(find('[data-reverse="undo"]')) === undo) throw new Error("Undo availability mismatch");
        if (stage === "finish") {
          find('[data-reverse="finish"]').click();
          await until("finish review", () => find("#reverse-dialog").open);
          const output = find("#reverse-changes input");
          if (!output?.disabled || !apply.disabled || !find("#reverse-status").textContent.includes(".ucmanifest")) {
            throw new Error("Missing finish review " + find("#reverse-status").textContent);
          }
          find("#reverse-changes button").click();
          await until("review generated file", () => find("#compare-dialog").open);
          if (find("#compare-right").textContent !== "Generated from UC") throw new Error("Missing output comparison");
          find("#compare-close").click();
          output.click();
          if (apply.disabled || !output.checked || !output.isConnected || !apply.onclick) {
            throw new Error("Finish approval missing " + JSON.stringify({
              disabled:apply.disabled, checked:output.checked, connected:output.isConnected,
              handler:Boolean(apply.onclick), status:find("#reverse-status").textContent,
              summary:find("#reverse-count").textContent,
            }));
          }
          apply.click();
          if (find("#reverse-dialog").open) throw new Error("Finish blocked " + find("#reverse-status").textContent);
          await until("import finalized", () => !find('[data-reverse="finish"]') && !find("#build-project").disabled);
          if (find('[data-reverse="undo"]') || await saved() !== expected) throw new Error("Finish changed UC or retained undo");
          find("#build-project").click();
          await until("generate after import", () => lastBuild() && !view().state.readOnly);
          if (lastBuild().severity === "error") throw new Error("Generation blocked after finish");
          localStorage.setItem(id, "watch");
        } else localStorage.setItem(id, undo ? "finish" : "reverseUndo");
      }
    } finally { window.confirm = original; }
    await report(stage);
    await close();
    return;
  }
  if (stage === "versionExit" || stage === "validationExit") {
    document.querySelector("#toolchains").click();
    const tools = document.querySelector("#tool-dialog");
    const section = () => tools.querySelector("#tool-list section");
    await until("Python toolchain", () => section()?.querySelector("h3")?.textContent.startsWith("CPython"));
    const picker = section().querySelector("select");
    const expected = import.meta.env.UC_PREVIEW_CHECKER;
    if (picker) {
      picker.value = expected;
      picker.dispatchEvent(new Event("change"));
    }
    if (section().querySelector("code")?.textContent !== expected) throw new Error("Missing isolated test checker");
    const button = stage === "versionExit" ? section().querySelector("button") : section().querySelector(".tool-validate");
    button.click();
    const deadline = performance.now() + 3500;
    for (;;) {
      const marker = await invoke("read_source", {relativePath:stage + ".uc"}).catch(() => "");
      if (marker.startsWith("// ") && marker.endsWith("\n")) break;
      if (performance.now() > deadline) throw new Error("Checker did not signal startup: " + section().textContent);
      await new Promise(resolve => setTimeout(resolve, 20));
    }
    if (!button.textContent.startsWith("Cancel")) throw new Error("Checker finished before quit");
    localStorage.setItem(id, stage === "versionExit" ? "validationExit" : "baseline");
    await report(stage);
    if (stage === "versionExit") await close();
    else {
      const event = new KeyboardEvent("keydown", {key:"q",ctrlKey:true,bubbles:true,cancelable:true});
      tools.dispatchEvent(event);
      if (!event.defaultPrevented || tools.open) throw new Error("Validation blocked quit");
    }
    return;
  }
  if (stage === "blockedCleanup") {
    const warning = document.querySelector("#quit-recovery-dialog");
    document.querySelector("#toolchains").click();
    const tools = document.querySelector("#tool-dialog");
    if (!tools.open) throw new Error("Missing toolchain dialog before exit");
    const quit = new KeyboardEvent("keydown", {key:"q",ctrlKey:true,bubbles:true,cancelable:true});
    tools.dispatchEvent(quit);
    if (!quit.defaultPrevented || tools.open) throw new Error("Quit did not dismiss toolchain scan");
    await until("cleanup failure prompt", () => warning.open);
    if (document.activeElement !== warning.querySelector('[value="stay"]')) throw new Error("Unsafe exit default");
    warning.querySelector('[value="stay"]').click();
    await until("resumed after cleanup failure", () => !warning.open && !view().state.readOnly);
    if (await saved() !== initial) throw new Error("Cleanup failure changed the source");
    await close();
    await until("second cleanup failure prompt", () => warning.open);
    localStorage.setItem(id, "versionExit");
    await report(stage);
    warning.querySelector('[value="quit"]').click();
    return;
  }
  const snapshot = await invoke("get_recovery_snapshot");
  if (snapshot.files.length || snapshot.unavailable.length) throw new Error("Unexpected recovery on restart");
  if (stage === "clean") {
    localStorage.setItem(id, "busy");
    await report(stage);
    await close();
    return;
  }
  if (stage === "busy") {
    const build = document.querySelector("#build-project");
    const replace = text => view().dispatch({changes:{from:0, to:view().state.doc.length, insert:text}});
    const generateAndQuit = () => {
      if (build.disabled) throw new Error("Generate unavailable before queued exit");
      build.click();
      if (!build.disabled) throw new Error("Generate did not start");
      for (let i = 0; i < 2; i++) {
        const event = new KeyboardEvent("keydown", {key:"q",ctrlKey:true,bubbles:true,cancelable:true});
        view().contentDOM.dispatchEvent(event);
        if (!event.defaultPrevented) throw new Error("Quit shortcut lost while generating");
      }
      if (!document.querySelector("#toast").textContent.includes("current operation finishes")) {
        throw new Error("Exit was not queued");
      }
    };
    const invalid = initial.replace('print("Hello from UC xD saved")', "print(missing)");
    if (invalid === initial || view().state.readOnly) throw new Error("Missing editable fixture on restart");
    replace(invalid);
    generateAndQuit();
    await until("queued exit after invalid Generate", () => dialog.open);
    if (lastBuild()?.severity !== "error" || await saved() !== initial ||
        view().state.doc.toString() !== invalid || !dialog.textContent.includes("src/main.uc")) {
      throw new Error("Rejected build lost a draft or changed the source");
    }
    document.querySelector("#unsaved-workspace-cancel").click();
    await until("resume after cancelled queued exit", () => !dialog.open && !view().state.readOnly);
    localStorage.setItem(id, "blockedCleanup");
    await report(stage);
    replace(initial.replace("xD saved", "xD queued"));
    generateAndQuit();
    return;
  }
  if (stage === "save") {
    await checkPreview(view, lastBuild, report);
    await checkDiagnosticJump(view, openOrigin);
  } else if (stage !== "discard" || !initial.includes("Hello from UC xD saved")) {
    throw new Error("Save and quit did not persist the last edit");
  }
  const baseline = await saved();
  const auto = document.querySelector("#auto-generate");
  if (!auto.checked) auto.click();
  if (!auto.checked) throw new Error("Auto Generate unavailable");
  function type(value) {
    const from = view().state.doc.toString().indexOf('");');
    if (from < 0 || view().state.readOnly) throw new Error("Source not editable");
    view().dispatch({changes:{from, insert:value}, userEvent:"input.type"});
  }
  async function prompt(request) {
    await request();
    await until("close prompt", () => dialog.open);
    if (!dialog.querySelector("#unsaved-workspace-files").textContent.includes("src/main.uc")) {
      throw new Error("Dirty source missing from close prompt");
    }
  }
  type(stage === "save" ? " save" : " discarded");
  await prompt(stage === "save" ? close : () => {
    const event = new KeyboardEvent("keydown", {key:"q", ctrlKey:true, bubbles:true, cancelable:true});
    view().contentDOM.dispatchEvent(event);
    if (!event.defaultPrevented) throw new Error("Ctrl+Q was not handled");
  });
  // Wait beyond both the recovery and Auto Generate timers with the prompt open.
  await new Promise(resolve => setTimeout(resolve, 2100));
  if (!dialog.open || await saved() !== baseline) throw new Error("Source changed during close prompt");
  if (!(await invoke("get_recovery_snapshot")).files.length) throw new Error("No recovery before close");
  if (stage === "save") {
    document.querySelector("#unsaved-workspace-cancel").click();
    await until("cancel", () => !dialog.open);
    auto.click();
    type("d");
    await prompt(() => {
      document.querySelector("#command-palette").click();
      const quit = [...document.querySelectorAll(".command-option")]
        .find(option => option.textContent.includes("Quit UC Studio"));
      if (!quit) throw new Error("Quit command missing");
      quit.click();
    });
    await new Promise(resolve => setTimeout(resolve, 100));
    if (!dialog.open || !dialog.matches(":modal")) throw new Error("Second prompt was dismissed");
  }
  localStorage.setItem(id, stage === "save" ? "discard" : "interrupt");
  await report(stage);
  document.querySelector("#unsaved-workspace-" + stage).click();
}
