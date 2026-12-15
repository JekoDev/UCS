import { translate as t } from "./i18n.js";
import { toolRows } from "./toolchains.js";

const key = import.meta.env?.UC_PREVIEW_FIXTURE ? "ucs.setup.test." + import.meta.env.UC_PREVIEW_FIXTURE : "ucs.setup.v1";

export function preferences(input) {
  const folder = input?.folder;
  return {
    done: input?.done === true,
    target: ["python","javascript","rust"].includes(input?.target) ? input.target : "python",
    folder: typeof folder === "string" && /^(?:\/|[a-z]:[\\/]|\\\\)/i.test(folder) &&
      !/[\x00-\x1f]/.test(folder) ? folder : "",
  };
}

export function projectDefaults(storage, warn) {
  let profile = preferences();
  try { profile = preferences(JSON.parse(storage().getItem(key))); } catch { /* Start with safe defaults. */ }
  return {
    read: () => ({ ...profile }),
    save(settings) {
      profile = preferences({ ...settings, done:true });
      try { storage().setItem(key,JSON.stringify(profile)); }
      catch { warn(t("Could not save defaults. Studio will use them for this session.")); }
    },
  };
}

export function firstRun({ dialog, language, defaults, inventory, browse, appearance, example }) {
  const field = name => dialog.querySelector("#setup-" + name);
  const pages = [...dialog.querySelectorAll("section")];
  let page = 0, folder = "", run = 0;
  let tools;
  function location() {
    field("folder").textContent = folder || t("Ask each time");
    field("folder").title = folder;
    field("clear").disabled = !folder;
  }
  function showTools() {
    const host = field("tools");
    host.replaceChildren();
    for (const row of toolRows(tools, [], null)) {
      const item = document.createElement("div");
      const name = document.createElement("strong");
      name.textContent = t(row.name) + " " + row.minimum + "+";
      const result = document.createElement("span");
      result.textContent = t(row.paths.length ? "Found on PATH" : "Not found on PATH");
      result.dataset.found = String(Boolean(row.paths.length));
      item.append(name,result);
      if (row.paths.length) {
        const path = document.createElement("code");
        path.textContent = row.paths.join("\n");
        item.append(path);
      }
      host.append(item);
    }
  }
  async function scan() {
    const ticket = ++run;
    field("scan").disabled = true;
    field("tools").textContent = t("Looking for tools…");
    tools = null;
    try {
      const rows = await inventory();
      if (ticket !== run || !dialog.open) return;
      tools = rows;
      showTools();
    } catch {
      if (ticket === run) field("tools").textContent = t("Could not scan PATH. You can continue without tools.");
    } finally {
      if (ticket === run) field("scan").disabled = false;
    }
  }
  function step(index) {
    page = index;
    const last = page === pages.length - 1;
    pages.forEach((section,i) => { section.hidden = i !== page; });
    field("progress").textContent = (page + 1) + " / " + pages.length;
    field("back").hidden = !page;
    field("next").hidden = last;
    field("finish").hidden = field("example").hidden = !last;
    field("error").textContent = "";
    if (page === 1) {
      if (tools) showTools();
      else if (!field("scan").disabled) void scan();
    }
    if (last) location();
    dialog.scrollTop = 0;
    pages[page].querySelector("h3").focus();
  }
  field("language").onchange = () => {
    language.value = field("language").value;
    language.dispatchEvent(new Event("change"));
  };
  field("appearance").onclick = appearance;
  field("next").onclick = () => step(page+1);
  field("back").onclick = () => step(page-1);
  field("scan").onclick = scan;
  field("browse").onclick = async () => {
    const ticket = run;
    field("error").textContent = "";
    try {
      const path = await browse();
      if (ticket === run && dialog.open && typeof path === "string") {
        folder = path;
        location();
      }
    } catch {
      if (ticket === run) field("error").textContent = t("Could not open folder picker.");
    }
  };
  field("clear").onclick = () => { folder = ""; location(); };
  function finish(sample) {
    defaults.save({ target:field("target").value, folder });
    dialog.close();
    if (sample) example();
  }
  field("finish").onclick = () => finish(false);
  field("example").onclick = () => finish(true);
  field("skip").onclick = () => { defaults.save(defaults.read()); dialog.close(); };
  return function openSetup() {
    if (dialog.open) return;
    run++;
    tools = null;
    const current = defaults.read();
    folder = current.folder;
    field("language").value = language.value;
    field("target").value = current.target;
    field("scan").disabled = false;
    field("skip").textContent = t(current.done ? "Cancel" : "Skip setup");
    dialog.showModal();
    step(0);
  };
}
