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
    stopTimer();
    if (disposed || document.visibilityState === "hidden") return;
    tick();
    timer = window.setInterval(tick, intervalMs);
  }

  document.addEventListener("visibilitychange", syncVisibility);
  syncVisibility();
  return () => {
    disposed = true;
    stopTimer();
    document.removeEventListener("visibilitychange", syncVisibility);
  };
}
