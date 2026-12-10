// Limit consecutive automatic reconnects. A stable authenticated connection
// or an explicit manual reconnect starts a new budget.
export const RECONNECT_DELAYS_MS = [1000, 2000, 4000, 8000, 16000] as const;
export const AUTH_TIMEOUT_MS = 15000;
export const STABLE_CONNECTION_MS = 60000;

export class ConsoleReconnectBudget {
  private attempts = 0;
  next(): number | null {
    if (this.attempts >= RECONNECT_DELAYS_MS.length) return null;
    return RECONNECT_DELAYS_MS[this.attempts++];
  }
  reset() {
    this.attempts = 0;
  }
}
