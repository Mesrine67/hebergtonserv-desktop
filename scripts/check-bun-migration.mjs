import assert from "node:assert/strict";
import { readFileSync, existsSync } from "node:fs";
const pkg = JSON.parse(readFileSync("package.json", "utf8"));
assert(existsSync("bun.lock"), "Bun lockfile missing");
assert.equal(pkg.overrides?.minimatch, "11.0.1");
assert.equal(pkg.overrides?.dompurify, "3.4.17");
assert.equal(pkg.patchedDependencies?.["monaco-editor@0.57.0"], "patches/monaco-editor@0.57.0.patch");
assert(existsSync(pkg.patchedDependencies["monaco-editor@0.57.0"]));
console.log("Bun migration preserves required overrides and Monaco patch.");
