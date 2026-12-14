import { diff } from "@codemirror/merge";
import { isolateHistory } from "@codemirror/commands";

// Each line, including its terminator, gets one shared non-surrogate code unit.
// This keeps competing edits to the same line together for explicit review.
export function mergePlan(base, mine, disk) {
  const [a, b, c] = [base, mine, disk].map(text => text.replace(/\r\n?/g, "\n"));
  if (a === b || b === c) return [c];
  if (a === c) return [b];
  const whole = () => [{ line: 1, base: a, mine: b, disk: c }];
  if (a.length + b.length + c.length > 3_000_000) return whole();
  const lines = [a, b, c].map(text => text.match(/[^\n]*\n|[^\n]+$/g) ?? []);
  if (lines.some(list => list.length > 100_000)) return whole();
  const ids = new Map();
  const encoded = lines.map(list => list.map(line => {
    if (!ids.has(line)) ids.set(line, String.fromCharCode(ids.size + 1));
    return ids.get(line);
  }).join(""));
  if (ids.size >= 0xd800) return whole();
  const edits = [1, 2].flatMap(side =>
    diff(encoded[0], encoded[side], {scanLimit: 500, timeout: 100}).map(change => ({
      from: change.fromA, to: change.toA, side,
      insert: lines[side].slice(change.fromB, change.toB).join(""),
    }))
  ).sort((x, y) => x.from - y.from || x.to - y.to);
  const slice = (from, to) => lines[0].slice(from, to).join("");
  const parts = [];
  let cursor = 0;
  for (let i = 0; i < edits.length;) {
    const from = edits[i].from;
    let to = from;
    const group = [];
    while (i < edits.length && (edits[i].from === from || edits[i].from < to)) {
      to = Math.max(to, edits[i].to);
      group.push(edits[i++]);
    }
    function render(side) {
      let pos = from;
      const text = [];
      for (const edit of group) {
        if (edit.side !== side) continue;
        text.push(slice(pos, edit.from), edit.insert);
        pos = edit.to;
      }
      return text.join("") + slice(pos, to);
    }
    const base = slice(from, to), mine = render(1), disk = render(2);
    parts.push(slice(cursor, from));
    if (mine === base || mine === disk) parts.push(disk);
    else if (disk === base) parts.push(mine);
    else parts.push({line: from + 1, base, mine, disk});
    cursor = to;
  }
  parts.push(slice(cursor));
  return parts;
}

export function mergedText(parts) {
  return parts.map(part => {
    if (typeof part === "string") return part;
    if (part.choice !== "mine" && part.choice !== "disk") throw new Error("Unresolved source conflict");
    return part[part.choice];
  }).join("");
}

export function reviewMerge(dialog, path, parts) {
  const get = id => dialog.querySelector("#merge-" + id);
  const conflicts = parts.filter(part => typeof part !== "string");
  get("path").textContent = path;
  const result = get("result");
  let index = 0;
  function display() {
    const conflict = conflicts[index];
    get("choices").hidden = !conflict;
    result.hidden = Boolean(conflict);
    get("apply").disabled = Boolean(conflict);
    if (conflict) {
      get("status").textContent = "Conflict " + (index + 1) + " of " + conflicts.length + " · original line " + conflict.line;
      for (const side of ["mine", "disk", "base"]) get(side).textContent = conflict[side] || "(empty)";
    } else {
      get("status").textContent = "Review and edit the combined source. Save separately after applying.";
      result.value = mergedText(parts);
    }
  }
  display();
  return new Promise(resolve => {
    let approved = false;
    for (const side of ["mine", "disk"]) get("use-" + side).onclick = () => {
      conflicts[index++].choice = side;
      display();
    };
    get("apply").onclick = () => { approved = true; dialog.close(); };
    get("cancel").onclick = () => dialog.close();
    dialog.onclose = () => {
      resolve(approved ? result.value : null);
      for (const id of ["apply", "cancel", "use-mine", "use-disk"]) get(id).onclick = null;
      for (const side of ["mine", "disk", "base"]) get(side).textContent = "";
      result.value = "";
      dialog.onclose = null;
    };
    dialog.showModal();
  });
}

export function applyMerge(view, text) {
  view.dispatch({
    changes: {from: 0, to: view.state.doc.length, insert: text},
    annotations: isolateHistory.of("full"), userEvent: "input.merge",
  });
}
