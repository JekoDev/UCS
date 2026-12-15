import { translate as uiText } from "./i18n.js";
const key = "uc-studio:recent-projects:v1";
const limit = 20;
const maxPinned = 5;
const valid = text => typeof text === "string" && text.length > 0 && text.length <= 32768 && !text.includes("\0");

function tabList(files, active) {
  const tabs = [];
  let size = 0;
  if (Array.isArray(files)) for (const file of files.slice(0,128)) {
    if (!["source","output"].includes(file?.kind) || !valid(file.path)) continue;
    if (size + file.path.length > 16384) continue;
    size += file.path.length;
    tabs.push({kind:file.kind, path:file.path});
  }
  const selected = tabs.find(tab => tab.kind === active?.kind && tab.path === active?.path);
  return {open_files:tabs, active_file:selected ?? null};
}

function projectInfo(project) {
  if (!valid(project?.root) || !valid(project.name)) return null;
  const targets = Array.isArray(project.targets) ? project.targets : [project.target];
  return {root:project.root, name:project.name, targets:targets.filter(valid).slice(0,8).map(t => t.slice(0,32))};
}

// The project picker and native open command remain responsible for opening
// directories. The history contains only display metadata and tab locations.
export function recentProjects(storage = () => window.localStorage) {
  let items = [];
  let warning = "";
  try {
    const data = JSON.parse(storage().getItem(key) ?? "[]");
    if (Array.isArray(data)) for (const row of data.slice(0,limit)) {
      const info = projectInfo(row);
      if (!info || items.some(item => item.root === info.root)) continue;
      const pinned = row.pinned === true && items.filter(item => item.pinned).length < maxPinned;
      items.push({...info, pinned, ...tabList(row.open_files,row.active_file)});
    }
  } catch {
    warning = "Could not read the recent project list.";
  }

  function persist() {
    try {
      storage().setItem(key,JSON.stringify(items));
      warning = "";
    } catch {
      warning = "Changes to this list are available for this session only.";
    }
  }

  return {
    get warning() { return warning; },
    list(query = "") {
      const terms = query.toLowerCase().trim().split(/\s+/);
      return items.filter(item => {
        const label = [item.name,item.root,...item.targets].join(" ").toLowerCase();
        return terms.every(term => label.includes(term));
      }).sort((a,b) => Number(b.pinned) - Number(a.pinned));
    },
    remember(project, startup = false) {
      const info = projectInfo(project);
      if (!info) return;
      const previous = items.find(row => row.root === info.root);
      if (startup && !previous) return;
      const row = {...(previous ?? {pinned:false,...tabList()}), ...info};
      items = [row,...items.filter(item => item.root !== info.root)];
      if (items.length > limit) items.splice(items.findLastIndex(item => !item.pinned),1);
      persist();
    },
    saveTabs(root, files, active) {
      const row = items.find(item => item.root === root);
      if (!row) return;
      Object.assign(row,tabList(files,active));
      persist();
    },
    pin(root) {
      const row = items.find(item => item.root === root);
      if (!row || (!row.pinned && items.filter(item => item.pinned).length >= maxPinned)) return false;
      row.pinned = !row.pinned;
      persist();
      return true;
    },
    forget(root) {
      items = items.filter(item => item.root !== root);
      persist();
    },
    clearUnpinned() {
      items = items.filter(item => item.pinned);
      persist();
    },
  };
}

export function recentDialog(dialog, history, current, load, browse) {
  const query = dialog.querySelector("input");
  const results = dialog.querySelector(".recent-list");
  const note = dialog.querySelector(".recent-note");
  const clear = dialog.querySelector(".recent-clear");
  function render() {
    const matches = history.list(query.value);
    results.replaceChildren();
    clear.disabled = !history.list().some(item => !item.pinned);
    note.textContent = history.warning || uiText("Removing an entry only changes this list. Project files stay on disk.");
    if (!matches.length) {
      const empty = document.createElement("p");
      empty.className = "quick-open-empty";
      empty.textContent = query.value.trim() ? uiText("No projects match this search.") : uiText("Open or create a project to see it here.");
      results.append(empty);
    }
    for (const item of matches) {
      const row = document.createElement("div");
      row.className = "recent-row";
      const open = document.createElement("button");
      open.type = "button";
      open.className = "recent-open";
      open.title = item.root;
      open.disabled = item.root === current();
      const name = document.createElement("strong");
      name.textContent = item.name;
      const path = document.createElement("span");
      path.textContent = item.root;
      const detail = document.createElement("small");
      detail.textContent = [open.disabled && uiText("Current"), item.pinned && uiText("Pinned"),
        ...item.targets, item.open_files.length && (item.open_files.length + (item.open_files.length === 1 ? " tab" : " tabs"))]
        .filter(Boolean).join(" · ");
      open.append(name,detail,path);
      open.onclick = () => { dialog.close(); void load(item.root,item); };
      const pin = document.createElement("button");
      pin.type = "button";
      pin.className = "button button-quiet recent-pin";
      pin.textContent = item.pinned ? uiText("Unpin") : uiText("Pin");
      pin.setAttribute("aria-label",pin.textContent + " " + item.name);
      pin.onclick = () => {
        if (!history.pin(item.root)) {
          note.textContent = uiText("Up to five projects can be pinned. Unpin one first.");
          return;
        }
        render();
        [...results.querySelectorAll(".recent-open")].find(el => el.title === item.root)?.nextElementSibling.focus();
      };
      const remove = document.createElement("button");
      remove.type = "button";
      remove.className = "button button-quiet recent-remove";
      remove.textContent = uiText("Remove");
      remove.setAttribute("aria-label",document.documentElement.lang === "de" ? item.name + " aus der Liste entfernen" : "Remove " + item.name + " from recent projects");
      remove.onclick = () => { history.forget(item.root); render(); query.focus(); };
      row.append(open,pin,remove);
      results.append(row);
    }
  }
  query.oninput = render;
  query.onkeydown = event => {
    if (event.isComposing || event.key !== "Enter") return;
    event.preventDefault();
    results.querySelector(".recent-open:not(:disabled)")?.click();
  };
  clear.onclick = () => { history.clearUnpinned(); render(); query.focus(); };
  dialog.querySelector(".recent-browse").onclick = () => { dialog.close(); void browse(); };
  return () => {
    query.value = "";
    render();
    dialog.showModal();
    query.focus();
  };
}
