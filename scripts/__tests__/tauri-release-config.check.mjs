import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { validateTauriReleaseConfig } from "../validate-tauri-release-config.mjs";

const version = JSON.parse(readFileSync(new URL("../../package.json", import.meta.url))).version;
const config = () => JSON.parse(readFileSync(new URL("../../src-tauri/tauri.conf.json", import.meta.url)));

test("the checked-in Tauri config satisfies the Windows release contract", () => {
  validateTauriReleaseConfig(config(), version);
});

for (const [description, edit, error] of [
  ["stale user agent", (c) => { c.app.windows[0].userAgent = "hebergtonserv.desktop/0.0.0"; }, /user agent/],
  ["DevTools enabled", (c) => { c.app.windows[0].devtools = true; }, /DevTools/],
  ["implicit browser extensions", (c) => { delete c.app.windows[0].browserExtensionsEnabled; }, /browser extensions/],
  ["missing main window", (c) => { c.app.windows = []; }, /one main window/],
  ["identity change", (c) => { c.identifier += ".test"; }, /installed-profile migration/],
  ["bundling disabled", (c) => { c.bundle.active = false; }, /bundling/],
  ["implicit targets", (c) => { c.bundle.targets = "all"; }, /explicitly list/],
  ["missing MSI", (c) => { c.bundle.targets = ["nsis"]; }, /exactly MSI and NSIS/],
  ["missing updater artifacts", (c) => { c.bundle.createUpdaterArtifacts = false; }, /updater artifacts/],
]) {
  test(`rejects ${description}`, () => {
    const candidate = config();
    edit(candidate);
    assert.throws(() => validateTauriReleaseConfig(candidate, version), error);
  });
}
