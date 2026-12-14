// One instance per adapter process. The transport delivers parsed DAP messages.
export class DebugClient {
  #send;
  #notify;
  #timeout;
  #pending = new Map();
  #seq = 0;
  #epoch = 0;
  #ready;
  #breakpointRequests = new Map();
  #phase = "new";
  #thread;
  #exitCode;
  #remaining = 256 * 1024;

  constructor(send, notify, timeout = 10000) {
    this.#send = send;
    this.#notify = notify;
    this.#timeout = timeout;
  }

  get phase() { return this.#phase; }

  #transition(phase, detail = {}) {
    this.#phase = phase;
    this.#epoch++;
    this.#notify({type:"state", phase, ...detail});
  }

  #request(command, args = {}) {
    if (this.#phase === "closed") return Promise.reject(Error("Debug session closed"));
    const seq = ++this.#seq;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => this.close("Debug request timed out: " + command), this.#timeout);
      this.#pending.set(seq, {resolve, reject, timer, command});
      try {
        Promise.resolve(this.#send({seq, type:"request", command, arguments:args}))
          .catch(error => this.close(String(error)));
      } catch (error) {
        this.close(String(error));
      }
    });
  }

  receive(message) {
    if (this.#phase === "closed") return;
    if (message.type === "response") {
      const request = this.#pending.get(message.request_seq);
      if (!request) return;
      if (message.command !== request.command) return this.close("Mismatched debug response");
      this.#pending.delete(message.request_seq);
      clearTimeout(request.timer);
      if (message.success) request.resolve(message.body ?? {});
      else request.reject(Error(message.message || "Debug request failed"));
      return;
    }
    if (message.type !== "event") return;
    const body = message.body ?? {};
    switch (message.event) {
      case "initialized":
        this.#ready?.resolve();
        break;
      case "stopped":
        if (this.#phase !== "running") return;
        this.#thread = body.threadId;
        this.#transition("stopped", {reason:body.reason, text:body.text});
        break;
      case "output": {
        if (!this.#remaining || !body.output) break;
        const text = body.output.slice(0, this.#remaining);
        this.#remaining -= text.length;
        this.#notify({type:"output", category:body.category,
          text:text + (this.#remaining ? "" : "\n[debug output limit reached]")});
        break;
      }
      case "exited":
        this.#exitCode = body.exitCode;
        break;
      case "terminated":
        if (this.#phase !== "closing") void this.stop("disconnect");
        break;
    }
  }

  async launch({breakpoints = [], stopOnEntry = true, exceptions = true} = {}) {
    if (this.#phase !== "new") throw Error("Debug session already started");
    this.#transition("starting");
    try {
      await this.#request("initialize", {adapterID:"uc-python", pathFormat:"path",
        linesStartAt1:true, columnsStartAt1:true, supportsVariableType:false});
      const ready = new Promise((resolve, reject) => {
        this.#ready = {resolve, reject, timer:setTimeout(() => this.close("Adapter did not initialize"), this.#timeout)};
      });
      // Some adapters defer the launch response until configurationDone.
      const launched = this.#request("launch", {stopOnEntry});
      launched.catch(error => this.close(error.message));
      await ready;
      clearTimeout(this.#ready.timer);
      this.#ready = null;
      const {sources} = await this.#request("loadedSources");
      this.#notify({type:"sources", sources});
      await this.#request("setExceptionBreakpoints", {filters:exceptions ? ["all"] : []});
      for (const {source, points} of breakpoints) await this.setBreakpoints(source, points);
      if (this.#phase !== "starting") throw Error("Debug startup cancelled");
      this.#thread = 1;
      this.#transition("running");
      await Promise.all([launched, this.#request("configurationDone")]);
    } catch (error) {
      this.close(error.message);
      throw error;
    }
  }

  async setBreakpoints(source, points) {
    const key = source.path || source.sourceReference;
    const token = {};
    this.#breakpointRequests.set(key, token);
    try {
      const {breakpoints} = await this.#request("setBreakpoints", {source, breakpoints:points});
      if (this.#breakpointRequests.get(key) !== token) return [];
      this.#notify({type:"breakpoints", source, breakpoints});
      return breakpoints;
    } finally {
      if (this.#breakpointRequests.get(key) === token) this.#breakpointRequests.delete(key);
    }
  }

  async source(sourceReference) {
    return (await this.#request("source", {sourceReference})).content;
  }

  async #inspect(command, args) {
    if (this.#phase !== "stopped") throw Error("Debug session is not paused");
    const epoch = this.#epoch;
    const result = await this.#request(command, args);
    if (epoch !== this.#epoch) throw Error("Debug stop expired");
    return result;
  }

  async stack() {
    return (await this.#inspect("stackTrace", {threadId:this.#thread})).stackFrames;
  }

  async locals(frameId) {
    const epoch = this.#epoch;
    const {scopes} = await this.#inspect("scopes", {frameId});
    if (epoch !== this.#epoch) throw Error("Debug stop expired");
    const scope = scopes.find(item => item.name === "Locals");
    if (!scope) return [];
    return (await this.#inspect("variables", {variablesReference:scope.variablesReference})).variables;
  }

  async watch(frameId, expression) {
    return (await this.#inspect("evaluate", {frameId, expression, context:"watch"})).result;
  }

  async resume(command = "continue") {
    if (this.#phase !== "stopped" || !["continue", "stepIn", "stepOut", "next"].includes(command))
      throw Error("Cannot resume this debug session");
    this.#transition("running");
    const epoch = this.#epoch;
    try {
      await this.#request(command, {threadId:this.#thread});
    } catch (error) {
      if (epoch === this.#epoch) this.#transition("stopped", {reason:"error", text:error.message});
      throw error;
    }
  }

  async pause() {
    if (this.#phase !== "running") throw Error("Debug session is not running");
    await this.#request("pause", {threadId:this.#thread});
  }

  async stop(command = "terminate") {
    if (command !== "terminate" && command !== "disconnect") throw Error("Invalid stop request");
    if (this.#phase === "closed" || this.#phase === "closing") return;
    this.#transition("closing");
    try {
      await this.#request(command);
    } catch (error) {
      this.close(error.message);
      return;
    }
    this.close();
  }

  close(error) {
    if (this.#phase === "closed") return;
    const cause = Error(error || "Debug session closed");
    for (const request of this.#pending.values()) {
      clearTimeout(request.timer);
      request.reject(cause);
    }
    this.#pending.clear();
    this.#breakpointRequests.clear();
    if (this.#ready) {
      clearTimeout(this.#ready.timer);
      this.#ready.reject(cause);
    }
    this.#transition("closed", {error, exitCode:this.#exitCode});
  }
}
