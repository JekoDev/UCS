// Adapter for the same read-only debugger dialog used by the Python DAP client.
// Only the reviewed source snapshot and fixed control messages cross IPC.
export function directDebugTransport(invoke, channel, notify) {
  let phase = "new", ticket, stopId, closing, frames = [], sources = [], revision = 0;
  const points = new Map();
  let queue = Promise.resolve();
  function transition(next, detail = {}) {
    phase = next;
    revision++;
    notify({type:"state",phase,...detail});
  }
  function output(text) {
    if (text) notify({type:"output",text});
  }
  function send(mode, list = []) {
    // Tauri may dispatch concurrent requests on different workers.
    const request = queue.then(() => {
      if (closing) throw Error("Debugger closed");
      return invoke("control_direct",{id:ticket,mode,points:list});
    });
    queue = request.catch(() => {});
    return request;
  }
  function receive(event) {
    if (phase === "closed") return;
    if (event.type === "sources") {
      sources = event.sources.map((item,index) => ({
        ...item,name:item.path,sourceReference:index+1,lines:new Set(item.lines ?? []),
      }));
      notify({type:"sources",sources});
    } else if (event.type === "stopped") {
      stopId = event.stop;
      output(event.output);
      frames = event.frames.map(frame => ({...frame,source:sources.find(s => s.path === frame.path)}));
      transition("stopped",{reason:event.reason,text:event.error});
    }
  }
  function paused(id) {
    if (phase !== "stopped" || !frames[id]) throw Error("Debug stop expired");
    return frames[id];
  }
  const client = {
    get phase() { return phase; },
    async stack() { return frames; },
    async source(ref) { return sources[ref-1].text; },
    async locals(id) { return paused(id).locals; },
    async watch(id,expression) {
      paused(id);
      const token = revision;
      const value = await invoke("watch_direct",{id:ticket,stop:stopId,frame:id,expression});
      if (token !== revision) throw Error("Debug stop expired");
      return value;
    },
    async setBreakpoints(source,list) {
      const token = revision;
      const verified = list.filter(point => source.lines.has(point.line))
        .map(point => ({path:source.path,...point}));
      const next = new Map(points);
      next.set(source.path,verified);
      await send("verify",[...next.values()].flat());
      if (token !== revision || phase !== "stopped") throw Error("Debug stop expired");
      points.set(source.path,verified);
      return list.map(point => source.lines.has(point.line) ? {verified:true} :
        {verified:false,message:"No executable UC statement on this line."});
    },
    async resume(mode) {
      if (phase !== "stopped") throw Error("Not paused");
      transition("running");
      const token = revision;
      try { await send(mode,[...points.values()].flat()); }
      catch (error) {
        if (revision === token) transition("stopped",{reason:"error",text:String(error)});
      }
    },
    async pause() { if (phase === "running") await send("pause"); },
  };
  function stop(detail = {}) {
    if (closing) return closing;
    closing = invoke("cancel_direct",{id:ticket});
    frames = [];
    sources = [];
    transition("closed",detail);
    return closing;
  }
  async function start({workspace,target,overrides,id,selected}) {
    ticket = id;
    transition("starting");
    let result;
    try {
      result = await invoke("debug_direct",{workspace,target,overrides,id,test:selected || null,
        progress:channel(receive)});
    } catch (error) {
      if (!closing) await stop({error:String(error)});
      return;
    }
    if (closing) return;
    output(result.output);
    await stop(result.error ? {error:result.error} : {exitCode:0});
  }
  return {client,start,stop};
}
