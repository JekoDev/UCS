"use strict";
const el = id => document.getElementById(id);
let token = "";
let busy = false;

function status(text, error = false) {
  el("status").textContent = text;
  el("status").classList.toggle("error", error);
}

function disconnect() {
  token = "";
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
  if (response.status === 409) throw Error("A product with that name already exists.");
  if (!response.ok) throw Error("Request failed (HTTP " + response.status + ").");
  return (await response.json()).message;
}

async function refresh() {
  const products = await request("/api/products");
  const rows = products.map(product => {
    const row = document.createElement("li");
    const title = document.createElement("strong");
    title.textContent = product.name;
    row.append(title, document.createElement("br"));
    for (const tag of product.tags) {
      const badge = document.createElement("span");
      badge.textContent = tag;
      row.append(badge);
    }
    return row;
  });
  el("products").replaceChildren(...rows);
  el("count").textContent = rows.length === 100 ? "Showing the first 100 products." :
    rows.length ? rows.length + (rows.length === 1 ? " product" : " products") : "No products yet.";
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
    status(error.message, true);
  } finally {
    busy = false;
    controls.forEach(control => control.disabled = false);
  }
}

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
el("refresh").onclick = () => run(async () => { await refresh(); status("Catalog refreshed."); });
el("disconnect").onclick = disconnect;
window.addEventListener("pagehide", disconnect);
