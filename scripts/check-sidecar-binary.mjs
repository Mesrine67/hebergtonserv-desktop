import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { performance } from "node:perf_hooks";

const dir = mkdtempSync(join(tmpdir(), "hts-sidecar-"));
try {
  const binary = join(dir, process.platform === "win32" ? "sidecar.exe" : "sidecar");
  const compile = spawnSync("bun", ["build", "scripts/sidecar/main.ts", "--compile", "--outfile", binary], {
    encoding: "utf8", timeout: 120_000, maxBuffer: 1024 * 1024, windowsHide: true,
  });
  assert.ifError(compile.error);
  assert.equal(compile.status, 0, compile.stderr);
  const request = JSON.stringify({ id: "smoke", version: 1, method: "diagnostic.version" });
  const start = performance.now();
  const result = spawnSync(binary, [], {
    input: Buffer.concat([Buffer.from("x".repeat(8192) + "\n" + request + "\n"), Buffer.from([255, 10]), Buffer.from(request)]),
    encoding: "utf8", timeout: 5000, maxBuffer: 1024 * 1024, windowsHide: true,
  });
  assert.ifError(result.error);
  assert.equal(result.status, 0, result.stderr);
  const invalid = { id: null, ok: false, error: "invalid_request" };
  assert.deepEqual(result.stdout.trim().split(/\r?\n/).map(line => JSON.parse(line)), [
    invalid,
    { id: "smoke", ok: true, result: { protocol: 1, runtime: "bun" } },
    invalid,
    invalid,
  ]);
  console.log(JSON.stringify({ platform: process.platform, binaryBytes: statSync(binary).size, processRoundTripMs: Math.round(performance.now() - start) }));
} finally {
  rmSync(dir, { recursive: true, force: true });
}
