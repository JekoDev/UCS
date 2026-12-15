import { EditorSelection } from "@codemirror/state";
import { isolateHistory } from "@codemirror/commands";
import { translate as t } from "./i18n.js";

const stale = () => Error(t("Source or project changed. Request a new edit."));

export function replacementText(answer) {
  let parsed;
  try { parsed = JSON.parse(answer); } catch { /* Invalid replies stay plain text. */ }
  if (!parsed || typeof parsed.replacement !== "string" || Object.keys(parsed).length !== 1)
    throw Error(t("Expected a JSON object with only a replacement string."));
  const text = parsed.replacement.replaceAll("\r\n","\n");
  if (!text.trim() || /[\u0000-\u0008\u000b-\u001f\u007f\u202a-\u202e\u2066-\u2069\ud800-\udfff]/u.test(text) ||
      new TextEncoder().encode(text).length > 65536)
    throw Error(t("Invalid replacement. Use nonempty UC text up to 64 KiB."));
  return text;
}

// Keep no strong references to old editor instances or full document trees
// in the conversation. The model never chooses a path or a range.
export function captureEdit({ root, entry, view }) {
  if (!root || entry?.kind !== "source" || !view || view.state.readOnly) throw stale();
  const { from, to } = view.state.selection.main;
  if (from === to || to - from > 65536) throw Error(t("Select UC text first."));
  return { root, path:entry.path, from, to, entry:new WeakRef(entry), doc:new WeakRef(view.state.doc) };
}

export async function reviewEdit(snapshot, answer, { current, validate, compare, active }) {
  const {root,path,from,to} = snapshot;
  const entry = snapshot.entry.deref();
  const doc = snapshot.doc.deref();
  const {view,auto} = current();
  const saved = entry?.savedText;
  function check() {
    const now = current();
    if (!active() || !doc || !entry || !view || now.blocked || now.root !== root ||
        now.entry !== entry || now.view !== view || entry.path !== path || now.auto !== auto ||
        view.state.readOnly || view.state.doc !== doc || entry.savedText !== saved) throw stale();
  }
  check();
  const insert = replacementText(answer);
  if (insert === doc.sliceString(from,to)) throw Error(t("The suggestion is unchanged."));
  const changes = view.state.changes({from,to,insert});
  const after = changes.apply(doc);
  const contents = after.toString();
  async function checkCandidate() {
    const overrides = current().overrides();
    const { diagnostics } = await validate({relativePath:path, contents, overrides, reviewedSource:saved});
    check();
    const latest = current().overrides();
    if (Object.keys(latest).length !== Object.keys(overrides).length ||
        Object.keys(overrides).some(key => latest[key] !== overrides[key])) throw stale();
    const error = diagnostics.find(item => item.severity === "error");
    if (error) throw Error([error.target,error.code,error.message || t("Invalid UC edit.")].filter(Boolean).join(" · "));
  }
  await checkCandidate();
  const approved = await compare({
    path, before:doc, after,
    left:t("Current editor"), right:t("Proposed UC"),
    label:t(auto ? "Apply and auto-generate" : "Apply to editor"),
  });
  if (!approved) return false;
  check();
  await checkCandidate();
  check();
  view.dispatch({changes, selection:EditorSelection.cursor(from + insert.length),
    annotations:isolateHistory.of("full"), scrollIntoView:true, userEvent:"input.model"});
  return true;
}
