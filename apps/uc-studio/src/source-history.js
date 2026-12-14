export function createSourceHistoryController({ invoke, getContext, redactError, loadIntoEditor, onClose }) {
  let snapshot = null;
  let errorMessage = null;
  let loading = false;
  let selectedId = null;
  let preview = null;
  let requestSequence = 0;
  const $ = (selector) => document.querySelector(selector);

  function render() {
    const entries = $("#source-history-entries");
    entries.replaceChildren();
    const { projectRoot, docEntry: current, actionBusy } = getContext();
    const activeMatches = current?.kind === "source"
      && snapshot?.path === current.path
      && snapshot?.root === projectRoot;
    const versions = snapshot?.versions || [];

    if (loading && !snapshot) {
      $("#source-history-summary").textContent = "Loading saved versions…";
      const item = document.createElement("div");
      item.className = "empty-state compact";
      item.textContent = "Reading local source history…";
      entries.append(item);
    } else if (errorMessage && !snapshot) {
      $("#source-history-summary").textContent = "Saved versions are unavailable.";
      const item = document.createElement("div");
      item.className = "empty-state compact";
      item.textContent = errorMessage;
      entries.append(item);
    } else if (!snapshot) {
      $("#source-history-summary").textContent = "No source history is loaded.";
      const item = document.createElement("div");
      item.className = "empty-state compact";
      item.textContent = "Choose File history on a UC source file.";
      entries.append(item);
    } else {
      $("#source-history-summary").textContent = `${snapshot.path} · ${versions.length} saved version${versions.length === 1 ? "" : "s"} · stored locally, independent of Git`;
      if (!versions.length) {
        const item = document.createElement("div");
        item.className = "empty-state compact";
        item.textContent = "No earlier saved versions. UC Studio records a version when a save replaces different on-disk contents.";
        entries.append(item);
      }
      for (const [index, version] of versions.entries()) {
        const row = document.createElement("button");
        row.type = "button";
        row.className = `source-history-version${version.id === selectedId ? " selected" : ""}`;
        row.setAttribute("aria-pressed", version.id === selectedId ? "true" : "false");
        row.disabled = loading;
        const time = document.createElement("time");
        const savedAt = new Date(version.saved_at_unix_ms);
        time.dateTime = savedAt.toISOString();
        time.textContent = savedAt.toLocaleString();
        const detail = document.createElement("span");
        detail.textContent = `Version ${versions.length - index} · ${version.size_bytes.toLocaleString()} bytes`;
        row.append(time, detail);
        row.addEventListener("click", () => { void selectVersion(version.id); });
        entries.append(row);
      }
    }

    $("#source-history-preview").textContent = errorMessage && snapshot
      ? errorMessage
      : loading
        ? "Loading selected version…"
        : preview
          ? preview.contents
          : "Choose a saved version to preview it.";
    const note = $("#source-history-note");
    if (activeMatches && current.dirty) {
      note.textContent = "Save or discard this file's unsaved edits before loading a historical version. Versions are stored in UC Studio's local application data and are independent of Git.";
    } else if (preview) {
      note.textContent = "Loading a version replaces the editor buffer only. Review it, then choose Save to write it to the project.";
    } else {
      note.textContent = "Versions are stored locally in UC Studio's application data, independently of Git. Up to 20 versions per file and 200 per project are retained within a 16 MiB cap; files larger than 1 MiB are not snapshotted, and oldest versions may be pruned.";
    }
    $("#source-history-load").disabled = actionBusy || loading || !activeMatches || Boolean(current?.dirty) || !preview;
  }

  async function open() {
    const { projectRoot, docEntry, actionBusy } = getContext();
    if (!projectRoot || actionBusy || !docEntry || docEntry.kind !== "source") return;
    const sequence = ++requestSequence;
    snapshot = null;
    errorMessage = null;
    loading = true;
    selectedId = null;
    preview = null;
    $("#source-history-dialog").showModal();
    render();
    try {
      const result = await invoke("local_source_history", { relativePath: docEntry.path });
      if (sequence !== requestSequence || getContext().projectRoot !== projectRoot) return;
      snapshot = { ...result, root: projectRoot };
    } catch (error) {
      if (sequence !== requestSequence || getContext().projectRoot !== projectRoot) return;
      errorMessage = redactError(String(error));
    } finally {
      if (sequence === requestSequence && getContext().projectRoot === projectRoot) {
        loading = false;
        render();
      }
    }
  }

  async function selectVersion(versionId) {
    if (!snapshot || loading || getContext().actionBusy) return;
    const reviewed = snapshot;
    const sequence = ++requestSequence;
    selectedId = versionId;
    preview = null;
    errorMessage = null;
    loading = true;
    render();
    try {
      const result = await invoke("read_local_source_history_version", {
        relativePath: reviewed.path,
        versionId,
      });
      if (sequence !== requestSequence || getContext().projectRoot !== reviewed.root) return;
      if (result.path !== reviewed.path || result.id !== versionId) {
        throw new Error("UC Studio returned a different source history version than the one selected.");
      }
      preview = result;
    } catch (error) {
      if (sequence !== requestSequence || getContext().projectRoot !== reviewed.root) return;
      errorMessage = redactError(String(error));
    } finally {
      if (sequence === requestSequence && getContext().projectRoot === reviewed.root) {
        loading = false;
        render();
      }
    }
  }

  async function loadSelected() {
    const { projectRoot, docEntry, actionBusy } = getContext();
    if (!docEntry || docEntry.kind !== "source" || !preview || actionBusy) return;
    if (docEntry.dirty) {
      errorMessage = "Save or discard the current edits before loading a historical version.";
      render();
      return;
    }
    if (projectRoot !== snapshot?.root || docEntry.path !== preview.path || preview.path !== snapshot?.path) {
      errorMessage = "The selected history version does not match the active source file.";
      render();
      return;
    }
    if (await loadIntoEditor(preview)) $("#source-history-dialog").close();
  }

  function reset() {
    requestSequence += 1;
    snapshot = null;
    errorMessage = null;
    loading = false;
    selectedId = null;
    preview = null;
    onClose?.();
  }

  $("#source-history-load").addEventListener("click", () => { void loadSelected(); });
  $("#source-history-close").addEventListener("click", () => $("#source-history-dialog").close());
  $("#source-history-cancel").addEventListener("click", () => $("#source-history-dialog").close());
  $("#source-history-dialog").addEventListener("close", reset);

  return { open, reset };
}
