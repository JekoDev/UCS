import de from "./de.js";

const fragments = new WeakMap();
const key = "ucs.locale.v1";
let locale = "en";
export const language = value => value === "de" ? "de" : "en";

export function translate(source, lang = locale) {
  return lang === "de" && Object.hasOwn(de, source) ? de[source] : source;
}

export function matchesCommand(command, query, lang = locale) {
  const {label, category} = command;
  const needle = query.trim().toLowerCase();
  return [label + " " + category, translate(label,lang) + " " + translate(category,lang)]
    .some(text => text.toLowerCase().includes(needle));
}

// Register only developer-authored markup, before inserting any project data.
// A replaced text node loses its binding. Never walk editor or project content
// to infer labels when the language changes.
export function bindTemplate(host) {
  const updates = [];
  const walker = document.createTreeWalker(host, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const original = node.data;
    const label = original.trim();
    if (!Object.hasOwn(de,label)) continue;
    updates.push(() => {
      node.data = original.replace(label, () => translate(label));
    });
  }
  for (const element of host.querySelectorAll("[title],[aria-label],[placeholder]")) {
    for (const attr of ["title","aria-label","placeholder"]) {
      const original = element.getAttribute(attr);
      if (!original || !Object.hasOwn(de, original)) continue;
      let previous = original;
      updates.push(() => {
        if (previous !== element.getAttribute(attr)) return;
        previous = translate(original);
        element.setAttribute(attr,previous);
      });
    }
  }
  function refresh() { for (const update of updates) update(); }
  refresh();
  fragments.set(host, refresh);
  host.dataset.uiFragment = "";
  return refresh;
}

const copies = new WeakMap();
export function setLabel(element, source) {
  element.textContent = translate(source);
  const node = element.firstChild;
  if (node && Object.hasOwn(de,source)) {
    element.dataset.uiCopy = "";
    copies.set(node,source);
  }
}

export function setupLanguage(host, changed, warn) {
  const select = host.querySelector("#ui-language");
  try { locale = language(localStorage.getItem(key)); } catch { locale = "en"; }
  document.documentElement.lang = select.value = locale;
  const refresh = bindTemplate(host);
  select.onchange = () => {
    locale = language(select.value);
    document.documentElement.lang = locale;
    refresh();
    for (const hostPart of host.querySelectorAll("[data-ui-fragment]")) fragments.get(hostPart)?.();
    for (const element of host.querySelectorAll("[data-ui-copy]")) {
      const node = element.firstChild;
      if (copies.has(node)) node.data = translate(copies.get(node));
    }
    changed();
    try { localStorage.setItem(key,locale); }
    catch { warn(locale === "de" ? "Sprache nur für diese Sitzung geändert." : "Language changed for this session only."); }
  };
}
