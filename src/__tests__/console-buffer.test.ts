import { describe, expect, it } from "vitest";
import { ConsoleBuffer, MAX_CONSOLE_LINES, MAX_CONSOLE_UNITS, MAX_CONSOLE_LINE_UNITS, mergeConsoleLines } from "../lib/console-buffer";

describe("console buffer", () => {
  it("keeps the most recent ordered lines", () => {
    const buffer = new ConsoleBuffer();
    for (let i = 0; i < MAX_CONSOLE_LINES + 20; i++) buffer.push(String(i));
    const lines = buffer.drain();
    expect(lines).toHaveLength(MAX_CONSOLE_LINES);
    expect(lines[0]).toBe("20");
    expect(lines[lines.length - 1]).toBe(String(MAX_CONSOLE_LINES + 19));
    expect(buffer.drain()).toEqual([]);
  });
  it("bounds both a single line and the aggregate", () => {
    const lines = mergeConsoleLines([], Array.from({ length: 100 }, () => "é".repeat(MAX_CONSOLE_LINE_UNITS + 10)));
    expect(lines.every(line => line.length <= MAX_CONSOLE_LINE_UNITS)).toBe(true);
    expect(lines.reduce((sum, line) => sum + line.length, 0)).toBeLessThanOrEqual(MAX_CONSOLE_UNITS);
  });
  it("clears queued output and appends newer history", () => {
    const buffer = new ConsoleBuffer();
    buffer.push("previous");
    buffer.clear();
    buffer.push("new");
    expect(mergeConsoleLines(["one"], buffer.drain())).toEqual(["one", "new"]);
  });
});
