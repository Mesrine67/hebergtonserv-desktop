// Experimental pure protocol: no filesystem, network, credentials or shell access.
export type Reply = { id: string; ok: true; result: { protocol: 1; runtime: "bun" } } | { id: string | null; ok: false; error: "invalid_request" | "unsupported_method" };
export function dispatch(line: string): Reply {
  const invalid = { id: null, ok: false, error: "invalid_request" } as const;
  if (new TextEncoder().encode(line).length > 4096) return invalid;
  let value: unknown;
  try { value = JSON.parse(line); } catch { return invalid; }
  if (!value || typeof value !== "object" || Array.isArray(value)) return invalid;
  const msg = value as Record<string, unknown>;
  if (typeof msg.id !== "string" || !/^[a-zA-Z0-9_-]{1,64}$/.test(msg.id) || msg.version !== 1 || typeof msg.method !== "string" || Object.keys(msg).some(key => !["id", "version", "method"].includes(key))) return invalid;
  if (msg.method !== "diagnostic.version") return { id: msg.id, ok: false, error: "unsupported_method" };
  return { id: msg.id, ok: true, result: { protocol: 1, runtime: "bun" } };
}
