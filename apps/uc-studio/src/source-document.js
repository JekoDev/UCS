import { Text } from "@codemirror/state";

// Same FNV-1a as Rust's recovery_content_hash. The prime is 2^40 + 435.
// The low product fits in 41 bits, so its carry is exact in a JS number.
export function recoveryContentHash(text) {
  let high = 0xcbf29ce4;
  let low = 0x84222325;
  const bytes = new TextEncoder().encode(text);
  for (let i = 0; i < bytes.length; i++) {
    low = (low ^ bytes[i]) >>> 0;
    const product = low * 435;
    const carry = Math.floor(product / 0x100000000);
    high = (Math.imul(high, 435) + (low << 8) + carry) >>> 0;
    low = product >>> 0;
  }
  return high.toString(16).padStart(8, "0") + low.toString(16).padStart(8, "0");
}

// CodeMirror Text values are immutable. Keep only the most recent version
// and flatten it once when a consumer needs a string (save, validation, etc.).
export class SourceDocument {
  #buffer;
  historyId = {};
  #savedText;
  #savedDoc;

  get savedText() {
    return this.#savedText;
  }

  set savedText(value) {
    this.#savedText = value;
    this.#savedDoc = undefined;
  }

  applyEditorChange(before, after, reviewRequired = false) {
    // Reuse the editor's immutable tree. Text.eq compares length and shared
    // subtrees first, without materializing the current buffer on every key.
    if (!this.dirty && this.#buffer === this.savedText) this.#savedDoc = before;
    if (!reviewRequired && !this.#savedDoc) {
      // Reopened drafts and edits during save may have no clean editor state.
      this.#savedDoc = Text.of(this.savedText.split(/\r\n?|\n/));
    }
    this.dirty = reviewRequired || !this.#savedDoc.eq(after);
    // CodeMirror normalizes line endings. Keep the original bytes for disk
    // checks when the visible content has returned to the saved version.
    this.text = this.dirty ? after : this.savedText;
  }


  // A new identity invalidates any editor still displaying the previous text.
  #editorSession = {};

  get editorSession() {
    return this.#editorSession;
  }

  constructor(path, contents) {
    this.kind = "source";
    this.key = "source:" + path;
    this.path = path;
    this.savedText = contents;
    this.#buffer = contents;
    this.dirty = false;
    this.diagnostics = [];
  }

  get text() {
    if (typeof this.#buffer !== "string") this.#buffer = this.#buffer.toString();
    return this.#buffer;
  }

  set text(value) {
    this.#buffer = value;
    this.#editorSession = {};
  }
}

// Each command passes the active source separately as contents.
export function otherSources(documents, active, dirtyOnly = false) {
  return Object.fromEntries([...documents.values()]
    .filter(entry => entry.kind === "source" && entry !== active && (!dirtyOnly || entry.dirty))
    .map(entry => [entry.path, entry.text]));
}
