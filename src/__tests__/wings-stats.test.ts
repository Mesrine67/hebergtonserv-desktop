import { expect, test } from "vitest";
import { parseWingsStats, resourcePollInterval } from "@/lib/wings-stats";

test("projects only known fields from a Wings stats event", () => {
  expect(parseWingsStats(JSON.stringify({ cpu_absolute: 215.5, memory_bytes: 4096, uptime: 65000, extra: "unused" }))).toEqual({ cpuPercent: 215.5, memoryBytes: 4096, uptimeMs: 65000 });
  expect(parseWingsStats('{"cpu_absolute":0,"memory_bytes":0}')).toEqual({ cpuPercent: 0, memoryBytes: 0, uptimeMs: null });
});

test("rejects malformed, oversized and invalid numeric events", () => {
  for (const raw of [null, {}, "null", "[]", "{", " ".repeat(16385), '{"cpu_absolute":-1,"memory_bytes":0}', '{"cpu_absolute":"5","memory_bytes":0}', '{"cpu_absolute":1e999,"memory_bytes":0}', '{"cpu_absolute":1,"memory_bytes":0.5}']) expect(parseWingsStats(raw)).toBeNull();
  expect(parseWingsStats('{"cpu_absolute":1,"memory_bytes":1,"uptime":-1}')?.uptimeMs).toBeNull();
});

test("HTTP polling slows only when an authenticated complete sample is present", () => {
  const full = { cpuPercent: 0, memoryBytes: 0, uptimeMs: 0 };
  expect(resourcePollInterval(true, full)).toBe(30000);
  expect(resourcePollInterval(false, full)).toBe(10000);
  expect(resourcePollInterval(true, null)).toBe(10000);
  expect(resourcePollInterval(true, { ...full, uptimeMs: null })).toBe(10000);
});
