import { setLabel, translate as t } from "./i18n.js";

const stale = () => Error(t("Source or project changed. Request a new edit."));

export async function attachSource({ workspace, root, path, editor, read, files }) {
  const valid = () => root && workspace()?.root === root && workspace().sources.includes(path);
  if (!valid()) throw stale();
  if (files.some(file => file.path === path)) throw Error(t("Remove the previous snapshot of this file first."));
  if (files.length >= 8) throw Error(t("Attach up to eight files."));
  const text = editor ? workspace().buffer(path) : await read(path);
  if (!valid() || typeof text !== "string") throw stale();
  const next = [...files, {path, origin:editor ? "editor" : "disk", text}];
  if (text.length > 65536 || new TextEncoder().encode(JSON.stringify(next)).length > 65536)
    throw Error(t("Attachments exceed 64 KiB. Select a smaller file or use a selection."));
  return next;
}

export function chatFiles(workspace, read) {
  const el = id => document.getElementById(id);
  const dialog = el("chat-files"), list = el("chat-attachments"), picker = el("chat-source");
  const add = el("chat-attach"), disk = el("chat-disk"), editor = el("chat-editor");
  const error = el("chat-file-error");
  let files = [], version = 0, root = null;
  function render() {
    list.replaceChildren();
    for (const file of files) {
      const row = document.createElement("div");
      const origin = document.createElement("span");
      setLabel(origin,file.origin === "disk" ? "Disk snapshot" : "Editor snapshot");
      const name = document.createElement("bdi");
      name.textContent = file.path;
      const remove = document.createElement("button");
      remove.className = "button button-quiet";
      setLabel(remove,"Remove attachment");
      remove.onclick = () => {
        files = files.filter(item => item !== file);
        render();
        add.focus();
      };
      row.append(origin,name,remove);
      list.append(row);
    }
  }
  function close() {
    version++;
    root = null;
    if (dialog.open) dialog.close();
    picker.replaceChildren();
    error.textContent = "";
  }
  function options() {
    disk.disabled = !picker.value;
    editor.disabled = disk.disabled || !workspace()?.open(picker.value);
  }
  picker.onchange = options;
  add.onclick = () => {
    const project = workspace();
    root = project?.root;
    picker.replaceChildren(new Option(t("Choose a UC source…"),""));
    for (const path of project?.sources ?? []) picker.add(new Option(path,path));
    if (!project?.sources.length) setLabel(error,"Open a UC project first.");
    picker.disabled = false;
    options();
    dialog.showModal();
  };
  async function attach(fromEditor) {
    const ticket = ++version;
    picker.disabled = disk.disabled = editor.disabled = true;
    try {
      const next = await attachSource({workspace,root,path:picker.value,editor:fromEditor,read,files});
      if (ticket !== version) return;
      files = next;
      close();
      render();
    } catch (reason) {
      if (ticket !== version) return;
      error.textContent = String(reason?.message || reason);
      picker.disabled = false;
      options();
    }
  }
  disk.onclick = () => attach(false);
  editor.onclick = () => attach(true);
  el("chat-file-cancel").onclick = close;
  dialog.oncancel = event => { event.preventDefault(); close(); };
  return {
    selected:() => files,
    clear() { close(); files = []; render(); },
    disable(value) {
      add.disabled = value;
      for (const button of list.querySelectorAll("button")) button.disabled = value;
    },
  };
}
