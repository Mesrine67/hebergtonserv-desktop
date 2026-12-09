import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
const dir = mkdtempSync(join(tmpdir(), "hts-bun-runner-"));
try {
  const result = JSON.parse(execFileSync(process.execPath, ["scripts/runner.mjs", "status", "--offline", "--json", "--runner-dir", join(dir, "absent")], {encoding:"utf8", timeout: 10000}));
  assert.equal(result.offline, true);
  assert.equal(result.executableFound, false);
  console.log("Bun runner offline smoke test passed.");
} finally {
  rmSync(dir, {recursive:true, force:true});
}
