import { bindTemplate, setLabel } from "./i18n.js";
import { keymap, runScopeHandlers } from "@codemirror/view";
import {
  SearchQuery, closeSearchPanel, findNext, findPrevious, getSearchQuery,
  openSearchPanel, replaceAll, replaceNext, search, searchKeymap, setSearchQuery,
} from "@codemirror/search";

export function replaceDocumentMatches(view) {
  const query = getSearchQuery(view.state);
  if (view.state.readOnly || !query.valid) return false;
  // Avoid allocating an unbounded array of changes for very broad expressions.
  let count = 0;
  const cursor = query.getCursor(view.state);
  let inserted = 0;
  const substitutions = query.regexp ? [...query.replace.matchAll(/\$(\$|&|\d+)/g)] : [];
  while (!cursor.next().done) {
    if (++count > 10000) return "More than 10,000 matches. Narrow your search.";
    inserted += query.replace.length;
    // Include repeated captures without constructing a potentially huge string.
    for (const [, token] of substitutions) {
      if (token === "$") continue;
      const groups = cursor.value.match;
      let reference = token === "&" ? "0" : token;
      while (reference.length && Number(reference) >= groups.length) reference = reference.slice(0, -1);
      if (reference) inserted += groups[Number(reference)]?.length ?? 0;
    }
    if (inserted > 10 * 1024 * 1024) return "Replacement text is too large. Narrow your search.";
  }
  if (!count || !replaceAll(view)) return "No matches";
  return `Replaced ${count} ${count === 1 ? "match" : "matches"}`;
}

function createPanel(view) {
  const dom = document.createElement("div");
  dom.className = "uc-find";
  dom.setAttribute("role", "search");
  dom.innerHTML = `
    <div>
      <input name="search" main-field="true" aria-label="Find in file" placeholder="Find in file" spellcheck="false">
      <button name="prev" title="Previous match (Shift+Enter)">Previous</button>
      <button name="next" title="Next match (Enter)">Next</button>
      <label><input type="checkbox" name="case">Match case</label>
      <label><input type="checkbox" name="word">Whole word</label>
      <label><input type="checkbox" name="re">Regex</label>
      <button name="close" aria-label="Close search" title="Close (Escape)">×</button>
    </div>
    <div class="uc-replace">
      <input name="replace" aria-label="Replace with" placeholder="Replace with" spellcheck="false">
      <button name="one">Replace</button>
      <button name="all">Replace all</button>
    </div>
    <output role="status" aria-live="polite"></output>`;
  bindTemplate(dom);
  const field = name => dom.querySelector(`[name="${name}"]`);
  const status = dom.querySelector("output");
  const input = field("search");
  const replacement = field("replace");
  const matchCase = field("case");
  const word = field("word");
  const regex = field("re");
  const replaceRow = dom.querySelector(".uc-replace");
  for (const button of dom.querySelectorAll("button")) button.type = "button";

  function refresh(state) {
    const query = getSearchQuery(state);
    if (input.value !== query.search) input.value = query.search;
    if (replacement.value !== query.replace) replacement.value = query.replace;
    matchCase.checked = query.caseSensitive;
    word.checked = query.wholeWord;
    regex.checked = query.regexp;
    replaceRow.hidden = state.readOnly;
    const invalid = Boolean(query.search && !query.valid);
    input.setAttribute("aria-invalid", String(invalid));
    setLabel(status, invalid ? "Invalid regular expression" : "");
    for (const name of ["prev", "next", "one", "all"]) field(name).disabled = !query.valid;
  }
  dom.addEventListener("input", () => {
    const query = new SearchQuery({
      search: input.value, replace: replacement.value, caseSensitive: matchCase.checked,
      regexp: regex.checked, wholeWord: word.checked,
    });
    view.dispatch({ effects: setSearchQuery.of(query) });
  });
  function run(action) {
    if (!getSearchQuery(view.state).valid) return;
    const result = action(view);
    setLabel(status, typeof result === "string" ? result : result ? "" : "No matches");
  }
  field("prev").onclick = () => run(findPrevious);
  field("next").onclick = () => run(findNext);
  field("one").onclick = () => run(replaceNext);
  field("all").onclick = () => run(replaceDocumentMatches);
  field("close").onclick = () => closeSearchPanel(view);
  dom.onkeydown = event => {
    if (event.isComposing) return;
    if (runScopeHandlers(view, event, "search-panel")) event.preventDefault();
    else if (event.key === "Enter" && (event.target === input || event.target === replacement)) {
      event.preventDefault();
      run(event.target === replacement ? replaceNext : event.shiftKey ? findPrevious : findNext);
    }
  };
  refresh(view.state);
  return {
    dom, top: true,
    mount() { input.focus(); input.select(); },
    update({ state, startState, docChanged }) {
      if (docChanged || state.readOnly !== startState.readOnly || getSearchQuery(state) !== getSearchQuery(startState)) {
        refresh(state);
      }
    },
  };
}

export function openReplace(view) {
  if (view.state.readOnly) return false;
  openSearchPanel(view);
  if (!getSearchQuery(view.state).valid) return true;
  const input = view.dom.querySelector('.uc-find [name="replace"]');
  input?.focus();
  input?.select();
  return true;
}

export const editorSearch = [
  search({ top: true, createPanel }),
  keymap.of([{ key: "Ctrl-h", run: openReplace, scope: "editor search-panel" }, ...searchKeymap]),
];
