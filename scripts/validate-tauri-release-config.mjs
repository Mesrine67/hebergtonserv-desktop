import assert from "node:assert/strict";

export function validateTauriReleaseConfig(config, version) {
  const mainWindows = config.app?.windows?.filter(({ label }) => label === "main");
  assert.equal(mainWindows?.length, 1, "Tauri must declare exactly one main window");
  const [main] = mainWindows;
  assert.equal(main.userAgent, `hebergtonserv.desktop/${version}`, "Tauri main user agent must match the release version");
  assert.equal(main.devtools, false, "Tauri release must explicitly disable DevTools");
  assert.equal(main.browserExtensionsEnabled, false, "Tauri release must explicitly disable browser extensions");
  assert.equal(config.identifier, "com.hebergtonserv.desktop", "Changing Tauri identity requires an installed-profile migration");
  assert.equal(config.bundle?.active, true, "Tauri release bundling must be enabled");
  assert.ok(Array.isArray(config.bundle.targets), "Tauri must explicitly list its release targets");
  assert.deepEqual([...config.bundle.targets].sort(), ["msi", "nsis"], "Tauri must bundle exactly MSI and NSIS");
  assert.equal(config.bundle.createUpdaterArtifacts, true, "Tauri must generate updater artifacts");
}
