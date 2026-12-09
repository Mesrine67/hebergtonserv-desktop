export const MAX_CONSOLE_LINES = 1000;
export const MAX_CONSOLE_UNITS = 1_000_000;
export const MAX_CONSOLE_LINE_UNITS = 16_000;

// Bound both the pending batch and rendered history. Units are UTF-16 code units,
// not encoded bytes; the bound therefore also covers multibyte messages.
export class ConsoleBuffer {
  private lines: string[] = [];
  private units = 0;

  push(value: string) {
    const line = value.slice(0, MAX_CONSOLE_LINE_UNITS);
    this.lines.push(line);
    this.units += line.length;
    while (this.lines.length > MAX_CONSOLE_LINES || this.units > MAX_CONSOLE_UNITS) {
      this.units -= this.lines.shift()!.length;
    }
  }

  drain(): string[] {
    const result = this.lines;
    this.clear();
    return result;
  }

  clear() {
    this.lines = [];
    this.units = 0;
  }
}

export function mergeConsoleLines(previous: readonly string[], incoming: readonly string[]): string[] {
  const buffer = new ConsoleBuffer();
  for (const line of previous) buffer.push(line);
  for (const line of incoming) buffer.push(line);
  return buffer.drain();
}
