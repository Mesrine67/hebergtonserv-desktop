// Only project documented numeric fields, never retain the raw event.
export const STATS_EXPIRY_MS = 15_000;
export const STATS_MIN_INTERVAL_MS = 1_000;
export type WingsStats = { cpuPercent: number; memoryBytes: number; uptimeMs: number | null };

function nonnegative(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value) && value >= 0;
}
function byteCount(value: unknown): value is number {
  return nonnegative(value) && Number.isSafeInteger(value);
}
export function parseWingsStats(raw: unknown): WingsStats | null {
  if (typeof raw !== "string" || raw.length > 16_384) return null;
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return null; }
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const stats = value as Record<string, unknown>;
  if (!nonnegative(stats.cpu_absolute) || !byteCount(stats.memory_bytes)) return null;
  return { cpuPercent: stats.cpu_absolute, memoryBytes: stats.memory_bytes, uptimeMs: byteCount(stats.uptime) ? stats.uptime : null };
}
export function resourcePollInterval(connected: boolean, stats: WingsStats | null): number {
  // Retain periodic HTTP refresh (including power-state/suspension metadata).
  return connected && stats !== null && stats.uptimeMs !== null ? 30_000 : 10_000;
}
