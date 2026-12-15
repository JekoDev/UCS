import { bindTemplate, translate as uiText } from "./i18n.js";
const key = "ucs.linter-extensions.v1";

export function registry(storage) {
  function read() {
    const list = JSON.parse(storage.getItem(key) ?? "[]");
    if (!Array.isArray(list) || list.length > 8 ||
        list.some(p => typeof p?.enabled !== "boolean" || typeof p?.data?.id !== "string")) {
      throw Error("Invalid local extension list.");
    }
    return list;
  }
  function change(id, update) {
    const list = read();
    const i = list.findIndex(p => p.data.id === id);
    const next = update(list[i]);
    if (i < 0 && next) list.push(next);
    if (i >= 0) list.splice(i, 1, ...(next ? [next] : []));
    if (list.length > 8) throw Error("Remove an extension before adding another (limit 8).");
    storage.setItem(key, JSON.stringify(list));
  }
  return {
    read,
    install: data => change(data.id, old => {
      if (old) throw Error("This ID is installed. Remove it before installing a replacement.");
      return { data, enabled: true };
    }),
    toggle: id => change(id, old => old && { ...old, enabled: !old.enabled }),
    remove: id => change(id, () => null),
  };
}

export function linterDialog(check, navigate) {
  const dialog = document.createElement("dialog");
  dialog.className = "modal";
  dialog.id = "linters";
  dialog.setAttribute("aria-labelledby", "lint-title");
  dialog.innerHTML = `
    <div class="modal-heading"><h2 id="lint-title">Linter extensions</h2>
      <button class="button button-secondary" data-close>Close</button></div>
    <p>Local to this Studio profile · Manual checks only · No plugin permissions</p>
    <div data-installed></div>
    <label>Open a JSON manifest<input type="file" accept=".json"></label>
    <textarea aria-label="Extension JSON" placeholder="Or paste a manifest from uc plugin init here" spellcheck="false"></textarea>
    <div><button class="button button-secondary" data-test>Test extension</button>
    <button class="button button-primary" data-install disabled>Install</button></div>
    <p role="status"></p><div data-results></div>`;
  bindTemplate(dialog);
  const get = selector => dialog.querySelector(selector);
  const local = registry(localStorage);
  const status = get("[role=status]");
  const input = get("textarea");
  const results = get("[data-results]");
  let reviewed;
  const reset = () => {
    reviewed = null;
    get("[data-install]").disabled = true;
    results.replaceChildren();
    status.textContent = "";
  };
  async function action(fn) {
    if (dialog.inert) return;
    dialog.inert = true;
    results.replaceChildren();
    status.textContent = uiText("Checking…");
    try { await fn(); }
    catch (error) { status.textContent = String(error); }
    finally { dialog.inert = false; }
  }
  function button(label, fn) {
    const b = document.createElement("button");
    b.className = "button button-secondary";
    b.textContent = label;
    b.onclick = () => action(fn);
    return b;
  }
  function render() {
    const host = get("[data-installed]");
    host.replaceChildren();
    for (const {data, enabled} of local.read()) {
      const row = document.createElement("article");
      const title = document.createElement("strong");
      title.textContent = data.id + " · " + data.version;
      const info = document.createElement("p");
      info.textContent = data.documentation;
      const run = button(uiText("Check saved project"), async () => {
        reset();
        status.textContent = uiText("Checking saved files…");
        const report = await check(JSON.stringify(data), true);
        status.textContent = data.id + " · " + report.total + " warnings" + (report.truncated ? " (first 200 shown)" : "");
        for (const item of report.findings) {
          const label = item.source + ":" + item.line + ":" + item.column + " · " + item.target +
            " · " + item.code + " · " + item.message;
          results.append(button(label, () => { dialog.close(); return navigate(item); }));
        }
      });
      run.disabled = !enabled;
      run.dataset.run = data.id;
      const toggle = button(uiText(enabled ? "Disable" : "Enable"), () => { local.toggle(data.id); reset(); render(); });
      let confirming = false;
      const remove = button(uiText("Remove"), () => {
        if (!confirming) {
          confirming = true;
          remove.textContent = uiText("Confirm removal");
          status.textContent = document.documentElement.lang === "de" ? data.id + " aus Studio entfernen? Die Originaldatei bleibt erhalten." : "Remove " + data.id + " from Studio? The original file stays on disk.";
          return;
        }
        local.remove(data.id); reset(); render();
      });
      row.append(title, info, run, toggle, remove);
      host.append(row);
    }
    if (!host.children.length) host.textContent = uiText("No extensions installed.");
  }
  get("[data-close]").onclick = () => dialog.close();
  dialog.onclose = () => dialog.remove();
  input.oninput = reset;
  get("input").onchange = event => action(async () => {
    reset();
    const file = event.target.files[0];
    if (!file) return;
    input.value = "";
    if (file.size > 65536) throw Error("Extension exceeds 64 KiB.");
    input.value = await file.text();
    event.target.value = "";
  });
  get("[data-test]").onclick = () => action(async () => {
    reset();
    status.textContent = uiText("Testing…");
    reviewed = await check(input.value, false);
    status.textContent = reviewed.id + " · " + reviewed.version + " · " + reviewed.tests.length +
      " tests passed\n" + reviewed.description + "\n" + reviewed.documentation;
    get("[data-install]").disabled = false;
  });
  get("[data-install]").onclick = () => action(() => {
    if (!reviewed) throw Error("Test the extension first.");
    local.install(reviewed);
    input.value = "";
    reset(); render();
    status.textContent = uiText("Installed. Select Check saved project to run.");
  });
  document.body.append(dialog);
  dialog.showModal();
  try { render(); } catch (error) { status.textContent = String(error); }
}
