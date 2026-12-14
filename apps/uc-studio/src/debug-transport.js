import {DebugClient} from "./debug-client.js";

// One reservation owns one native process. The backend invalidates its ticket
// before killing the child, even if a launch command is still compiling.
export function debugTransport(invoke, channel, notify, timeout = 10000) {
  let reservation, ticket, closing, timer, cancelStart;
  let queue = Promise.resolve();
  const client = new DebugClient(packet => {
    queue = queue.then(async () => {
      if (closing) throw Error("Debugger closed");
      return invoke("send_debug", {ticket:await reservation, packet});
    });
    return queue;
  }, event => {
    if (event.phase === "closed") void stop().catch(() => {});
    notify(event);
  }, timeout);

  function stop() {
    if (closing) return closing;
    clearTimeout(timer);
    cancelStart?.(Error("Debugger startup cancelled"));
    // A pending reservation has no child. Its eventual reply is retired by
    // launch() without keeping the window open for the IPC round trip.
    closing = ticket == null ? Promise.resolve() : Promise.resolve().then(() => invoke("stop_debug", {ticket}));
    client.close();
    return closing;
  }

  async function start(input, options) {
    if (reservation || closing) throw Error("Debug transport already used");
    reservation = invoke("reserve_debug");
    const progress = channel(message => {
      if (closing) return;
      if (message.type === "transportClosed") {
        client.close(client.phase === "closing" ? undefined : "Python debugger exited unexpectedly");
      } else client.receive(message);
    });
    try {
      const deadline = new Promise((_, reject) => {
        cancelStart = reject;
        timer = setTimeout(() => reject(Error("Debugger startup timed out")), timeout);
      });
      const launch = async () => {
        ticket = await reservation;
        if (closing) {
          await invoke("stop_debug", {ticket});
          return;
        }
        const pid = await invoke("launch_debug", {...input, ticket, progress});
        if (closing) throw Error("Debugger startup cancelled");
        notify({type:"process", pid});
      };
      await Promise.race([launch(), deadline]);
      clearTimeout(timer);
      await client.launch(options);
    } catch (error) {
      client.close(String(error));
      await stop().catch(() => {});
      throw error;
    } finally {
      cancelStart = null;
      clearTimeout(timer);
    }
  }

  return {client, start, stop};
}
