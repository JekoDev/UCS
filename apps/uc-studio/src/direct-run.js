import { setLabel, translate as t } from "./i18n.js";

export function sameRequest(a,b) {
  return a && b && a.workspace === b.workspace && a.target === b.target &&
    Object.keys(a.overrides).length === Object.keys(b.overrides).length &&
    Object.keys(a.overrides).every(key => a.overrides[key] === b.overrides[key]);
}

export function directRunner(invoke, current, jump, debug) {
  const el = key => document.getElementById("direct-"+key);
  const dialog = el("dialog"), dirty = el("draft"), entry = el("entry");
  const status = el("status"), output = el("output"), origin = el("origin");
  let revision = 0, review = null, cancelling = Promise.resolve();
  let checking = Promise.resolve();
  function controls(mode) {
    const running = mode === "running";
    el("debug").disabled = entry.disabled = el("start").disabled = mode !== "ready";
    el("refresh").disabled = dirty.disabled = running || mode === "checking";
    el("stop").hidden = !running;
  }
  function forget() {
    revision++;
    const id = review?.id;
    review = null;
    if (id) cancelling = invoke("cancel_direct",{id}).catch(() => {
      if (dialog.open) setLabel(status,"Could not confirm cancellation.");
    });
    return cancelling;
  }
  function clearResult() {
    output.textContent = "";
    origin.hidden = true;
    origin.onclick = null;
  }
  function close() {
    if (dialog.open) dialog.close();
    clearResult();
    entry.replaceChildren();
    el("project").textContent = "";
    el("drafts").textContent = "";
    return forget();
  }
  async function refresh() {
    const pending = forget();
    const token = revision;
    controls("checking");
    clearResult();
    entry.replaceChildren();
    setLabel(status,"Checking UC sources…");
    // Native review stores one snapshot. Finish an earlier review before
    // opening another so late results cannot replace the current snapshot.
    await Promise.all([pending,checking]);
    if (token !== revision) return;
    try {
      const request = current(dirty.checked);
      if (!request) throw Error(t("Open a UC project first."));
      const drafts = dirty.checked ? request : current(true);
      el("warning").hidden = dirty.checked || !drafts || !Object.keys(drafts.overrides).length;
      el("project").textContent = request.workspace + " · " + request.target;
      el("drafts").textContent = Object.keys(request.overrides).join("\n");
      const check = invoke("review_direct",request);
      checking = check.then(() => {}, () => {});
      const {id,tests} = await check;
      if (token !== revision) {
        await invoke("cancel_direct",{id});
        return;
      }
      review = {id,request};
      entry.add(new Option("main",""));
      for (const name of tests) entry.add(new Option("@test "+name,name));
      setLabel(status,"Ready to run");
      controls("ready");
    } catch (error) {
      if (token !== revision) return;
      status.textContent = t(String(error?.message ?? error));
      controls("error");
    }
  }
  async function run() {
    if (!review || el("start").disabled) return;
    const token = ++revision;
    const {id,request} = review;
    controls("running");
    clearResult();
    setLabel(status,"Running UC…");
    const start = performance.now();
    try {
      if (!sameRequest(request,current(dirty.checked))) throw Error("Sources changed. Review the project again.");
      const result = await invoke("run_direct",{...request,id,test:entry.value || null});
      if (token !== revision) return;
      output.textContent = result.output;
      status.textContent = (result.error || t("Finished")) + " · " + Math.round(performance.now()-start) + " ms";
      if (result.origin) {
        origin.hidden = false;
        origin.onclick = () => {
          void close();
          jump({...result.origin, root:request.workspace,target:request.target},t("Source changed. Run UC again."));
        };
      }
      controls("ready");
    } catch (error) {
      if (token !== revision) return;
      status.textContent = t(String(error?.message ?? error));
      controls("error");
    }
  }
  el("debug").onclick = () => {
    if (!review || el("debug").disabled) return;
    const {id,request} = review;
    if (!sameRequest(request,current(dirty.checked))) {
      setLabel(status,"Sources changed. Review the project again.");
      controls("error");
      return;
    }
    const selected = entry.value || null;
    // Transfer the reviewed ticket to the debugger. Its close handler releases it.
    review = null;
    void close();
    debug({...request,id,selected,direct:true});
  };
  el("stop").onclick = () => {
    controls("error");
    setLabel(status,"Run stopped.");
    void forget();
  };
  dirty.onchange = el("refresh").onclick = refresh;
  el("start").onclick = run;
  el("close").onclick = close;
  dialog.oncancel = event => { event.preventDefault(); void close(); };
  return {
    open() {
      if (dialog.open || !current(false)) return;
      dirty.checked = false;
      dialog.showModal();
      void refresh();
    },
    close,
  };
}
