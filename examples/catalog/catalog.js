"use strict";
const el = id => document.getElementById(id);
let token = "";
let busy = false;
let cursors = [null];
let nextCursor = null;
let editing = null;

function updateNavigation() {
  el("previous").disabled = busy || cursors.length === 1;
  el("next").disabled = busy || nextCursor === null;
}

function status(text, error = false) {
  el("status").textContent = text;
  el("status").classList.toggle("error", error);
}

function disconnect() {
  token = "";
  closeEditor();
  cursors = [null];
  nextCursor = null;
  updateNavigation();
  el("token").value = "";
  el("create").reset();
  el("products").replaceChildren();
  el("count").textContent = "";
  el("catalog").hidden = true;
  el("connect").hidden = false;
  status("Disconnected.");
}

async function request(path, product) {
  const response = await fetch(path, {
    method: product ? "POST" : "GET",
    headers: {Authorization: "Bearer " + token, "Content-Type": "application/json"},
    body: product ? JSON.stringify(product) : undefined,
    cache: "no-store", credentials: "omit", redirect: "error"
  });
  if (response.status === 401) {
    disconnect();
    throw Error("Check the access token and reconnect.");
  }
  if (response.status === 409) throw Error(path.endsWith("/add") ?
    "A product with that name already exists." :
    "The product changed, was deleted or the name is taken. Cancel and refresh before retrying.");
  if (!response.ok) throw Error("Request failed (HTTP " + response.status + ").");
  return (await response.json()).message;
}

async function refresh(history = cursors) {
  const after = history.at(-1);
  const page = await request("/api/products/page", {first: after === null, after: after ?? "0"});
  if (!token) return;
  if (page.keys?.length !== page.items.length) throw Error("Catalog version mismatch. Rebuild the routes.");
  const rows = page.items.map((product, index) => {
    const row = document.createElement("li");
    const title = document.createElement("strong");
    title.textContent = product.name;
    row.append(title, document.createElement("br"));
    for (const tag of product.tags) {
      const badge = document.createElement("span");
      badge.textContent = tag;
      row.append(badge);
    }
    const tools = document.createElement("div");
    tools.className = "row";
    for (const action of ["Edit", "Delete"]) {
      const button = document.createElement("button");
      button.className = action === "Delete" ? "quiet danger" : "quiet";
      button.textContent = action;
      button.setAttribute("aria-label", action + " " + product.name);
      button.onclick = () => openEditor(page.keys[index], product, action === "Delete");
      tools.append(button);
    }
    row.append(tools);
    return row;
  });
  el("products").replaceChildren(...rows);
  cursors = history;
  nextCursor = page.more ? page.cursor : null;
  el("count").textContent = "Page " + cursors.length + " · " +
    (rows.length ? rows.length + (rows.length === 1 ? " product" : " products") :
      cursors.length === 1 ? "No products yet." : "No products left on this page.");
  el("connect").hidden = true;
  el("catalog").hidden = false;
}

async function run(action) {
  if (busy) return;
  busy = true;
  const controls = document.querySelectorAll("input,button");
  controls.forEach(control => control.disabled = true);
  status("Working…");
  try { await action(); }
  catch (error) {
    if (!el("connect").hidden) token = "";
    if (editing) {
      el("edit-error").hidden = false;
      el("edit-error").textContent = error.message;
      status("Changes not confirmed. Refresh to check the catalog.", true);
    } else status(error.message, true);
  } finally {
    busy = false;
    controls.forEach(control => control.disabled = false);
    updateNavigation();
  }
}

function closeEditor() {
  editing = null;
  el("editor").close();
  el("edit-form").reset();
  originalFields.delete(el("edit-name"));
  el("edit-tags").replaceChildren();
  el("remove-warning").textContent = "";
  el("edit-error").hidden = true;
}

// A single-line input strips line breaks. Preserve unedited API values exactly.
const originalFields = new WeakMap();
function populate(field, value) {
  field.value = value;
  originalFields.set(field, {value, displayed: field.value});
}

function editedValue(field) {
  const original = originalFields.get(field);
  return field.value === original?.displayed ? original.value : field.value;
}

function addTag(value) {
  const row = document.createElement("div");
  row.className = "row";
  const field = document.createElement("input");
  field.setAttribute("aria-label", "Tag");
  populate(field, value);
  const remove = document.createElement("button");
  remove.type = "button";
  remove.className = "quiet";
  remove.textContent = "Remove";
  remove.onclick = () => { row.remove(); el("add-tag").focus(); };
  row.append(field, remove);
  el("edit-tags").append(row);
  return field;
}

function openEditor(key, expected, deleting) {
  if (busy) return;
  editing = {key, expected, deleting};
  el("edit-title").textContent = deleting ? "Delete product?" : "Edit product";
  el("remove-warning").hidden = !deleting;
  el("remove-warning").textContent = deleting ? "Permanently delete “" + expected.name + "” and its tags?" : "";
  el("fields").hidden = deleting;
  el("fields").disabled = deleting;
  populate(el("edit-name"), expected.name);
  if (!deleting) expected.tags.forEach(addTag);
  el("apply").textContent = deleting ? "Delete product" : "Save changes";
  el("apply").classList.toggle("danger", deleting);
  el("editor").showModal();
  el(deleting ? "cancel" : "edit-name").focus();
}

el("cancel").onclick = closeEditor;
el("editor").oncancel = event => {
  event.preventDefault();
  if (!busy) closeEditor();
};
el("add-tag").onclick = () => addTag("").focus();
el("edit-form").onsubmit = event => {
  event.preventDefault();
  if (!editing) return;
  run(async () => {
    const {key, expected, deleting} = editing;
    const body = {key, expected};
    if (!deleting) {
      const name = editedValue(el("edit-name"));
      if (!name.trim()) throw Error("Enter a product name.");
      const tags = Array.from(el("edit-tags").querySelectorAll("input"), editedValue);
      body.replacement = {name, tags};
    }
    await request(deleting ? "/api/products/delete" : "/api/products/update", body);
    closeEditor();
    const message = deleting ? "Product deleted." : "Product updated.";
    try {
      await refresh();
      if (deleting && !el("products").childElementCount && cursors.length > 1) {
        await refresh(cursors.slice(0, -1));
      }
    } catch (error) { throw Error(message + " " + error.message); }
    status(message);
  });
};

el("connect").onsubmit = event => {
  event.preventDefault();
  run(async () => {
    token = el("token").value;
    el("token").value = "";
    await refresh();
    status("Connected.");
  });
};
el("create").onsubmit = event => {
  event.preventDefault();
  run(async () => {
    const name = el("name").value.trim();
    if (!name) throw Error("Enter a product name.");
    const tags = el("tags").value.split(",").map(tag => tag.trim()).filter(Boolean);
    await request("/api/products/add", {name, tags});
    el("create").reset();
    try { await refresh(); }
    catch (error) { throw Error("Product saved. " + error.message); }
    status("Product saved.");
  });
};
el("next").onclick = () => run(async () => {
  if (nextCursor === null) return;
  await refresh([...cursors, nextCursor]);
  status("Page loaded.");
});
el("previous").onclick = () => run(async () => {
  if (cursors.length === 1) return;
  await refresh(cursors.slice(0, -1));
  status("Page loaded.");
});
el("refresh").onclick = () => run(async () => { await refresh(); status("Catalog refreshed."); });
el("disconnect").onclick = disconnect;
window.addEventListener("pagehide", disconnect);
