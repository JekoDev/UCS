// Keep the decision and shutdown transaction independent of the native event loop.
export function createWindowCloseHandler(actions) {
  let pending = false;
  let queued = false;

  async function request() {
    if (pending) return;
    if (actions.busy()) {
      if (!queued) actions.notifyQueued();
      queued = true;
      return;
    }
    queued = false;
    pending = true;
    let finalizing = false;
    let preserveRecovery = false;
    try {
      preserveRecovery = actions.hideRecovery();
      const choice = await actions.ask();
      const allowed = choice === "continue" || choice === "discard" ||
        (choice === "save" && await actions.save());
      if (!allowed) {
        if (preserveRecovery) await actions.restoreRecovery();
        return;
      }
      finalizing = true;
      actions.lock();
      await actions.flushSession({ discardChanges: choice === "discard" });
      if (!preserveRecovery) {
        try {
          await actions.clearRecovery();
        } catch (error) {
          // A locked snapshot must not trap the user in the app. A failed
          // source save above never reaches this decision.
          if (!actions.confirmKeepRecovery) throw error;
          if (!await actions.confirmKeepRecovery(error, choice)) {
            actions.resume(false);
            return;
          }
        }
      }
      await actions.destroy();
    } catch (error) {
      if (finalizing) actions.resume(preserveRecovery);
      actions.report(error);
      if (preserveRecovery) await actions.restoreRecovery();
    } finally {
      pending = false;
    }
  }

  return {
    request,
    get pending() { return pending || queued; },
    whenIdle() {
      if (!queued) return;
      // The completed operation may start another one before the next task.
      setTimeout(() => {
        if (!queued || actions.busy()) return;
        queued = false;
        void request();
      }, 0);
    },
  };
}
