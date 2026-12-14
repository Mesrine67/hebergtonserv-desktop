import assert from "node:assert/strict";
import { readFileSync, existsSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";

const pkg = JSON.parse(readFileSync("package.json", "utf8"));
const lock = Bun.JSONC.parse(readFileSync("bun.lock", "utf8"));
const pnpm = readFileSync("pnpm-lock.yaml", "utf8");
const policy = { minimatch: "11.0.10", "cross-spawn": "7.1.1", dompurify: "3.5.0" };
for (const [name, version] of Object.entries(policy)) {
  assert.equal(pkg.overrides?.[name], version);
  const records = Object.values(lock.packages).filter(record => Array.isArray(record) && record[0].startsWith(name + "@"));
  assert(records.length > 0, name + " missing from migrated lock");
  const marker = "  " + name + "@" + version + ":";
  const offset = pnpm.indexOf(marker);
  assert(offset >= 0, name + " missing from pnpm lock");
  const integrity = pnpm.slice(offset, offset + 500).match(/integrity: (sha512-[A-Za-z0-9+/=]+)/)?.[1];
  assert(integrity, name + " missing original integrity");
  for (const record of records) {
    assert.equal(record[0], name + "@" + version, "unexpected security dependency resolution");
    assert(record.includes(integrity), name + " integrity differs from pnpm lock");
  }
}

const patch = "patches/monaco-editor@0.57.0.patch";
assert.equal(pkg.patchedDependencies?.["monaco-editor@0.57.0"], patch);
assert(existsSync(patch));

if (process.argv.includes("--installed")) {
  const monacoFile = resolve("node_modules/monaco-editor/esm/vs/base/browser/dompurify/dompurify.js");
  const code = readFileSync(monacoFile, "utf8");
  assert.match(code, /export\s*\{\s*default\s*\}\s*from\s*['"]dompurify['"]/);
  assert(!code.includes("createDOMPurify"), "bundled sanitizer not replaced");
  let directory = dirname(createRequire(monacoFile).resolve("dompurify"));
  for (;;) {
    const candidate = join(directory, "package.json");
    if (existsSync(candidate)) {
      const metadata = JSON.parse(readFileSync(candidate, "utf8"));
      if (metadata.name === "dompurify") {
        assert.equal(metadata.version, policy.dompurify);
        break;
      }
    }
    const parent = dirname(directory);
    assert.notEqual(parent, directory, "could not identify Monaco's installed sanitizer");
    directory = parent;
  }
}
console.log("Bun migration preserves security resolutions and original integrity" +
  (process.argv.includes("--installed") ? ", including installed Monaco patch." : "."));
