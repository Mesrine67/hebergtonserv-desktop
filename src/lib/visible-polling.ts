/** Poll only while the document is visible. The caller owns in-flight IPC. */
export function startVisiblePolling(refresh: () => void | Promise<void>, intervalMs: number): () => void {
  let timer: number | undefined;
  let disposed = false;

  function stopTimer() {
    if (timer !== undefined) window.clearInterval(timer);
    timer = undefined;
  }

  function tick() {
    if (!disposed && document.visibilityState !== "hidden") void refresh();
  }

  function syncVisibility() {
    if (disposed || document.visibilityState === "hidden") {
      stopTimer();
      return;
    }
    // Duplicate visibility notifications must not restart the polling cadence.
    if (timer !== undefined) return;
    timer = window.setInterval(tick, intervalMs);
    tick();
  }

  document.addEventListener("visibilitychange", syncVisibility);
  syncVisibility();
  return () => {
    disposed = true;
    stopTimer();
    document.removeEventListener("visibilitychange", syncVisibility);
  };
}
