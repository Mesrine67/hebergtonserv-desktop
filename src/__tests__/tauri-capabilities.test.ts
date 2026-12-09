import handlerSource from "../../src-tauri/src/lib.rs?raw";
import buildSource from "../../src-tauri/build.rs?raw";
import mainSource from "../../src-tauri/capabilities/default.json?raw";
import consoleSource from "../../src-tauri/capabilities/console.json?raw";
import { test, expect } from "vitest";

const capability = (source: string) => JSON.parse(source) as { windows: string[]; permissions: string[] };
const main = capability(mainSource);
const consoleCapability = capability(consoleSource);

test("all custom IPC commands are declared and main has matching permissions", () => {
  const handlers = handlerSource.match(/\.invoke_handler\(tauri::generate_handler!\[([\s\S]*?)\]\)/)?.[1];
  expect(handlers).toBeTruthy();
  const names = handlers!.split(",").map(value => value.trim()).filter(Boolean).map(value => value.split("::").pop()!);
  const manifest = buildSource.match(/\.commands\(&\[([\s\S]*?)\]\)/)?.[1];
  expect(manifest).toBeTruthy();
  const declared = Array.from(manifest!.matchAll(/"([^"]+)"/g), match => match[1]);
  expect(declared.sort()).toEqual(names.sort());
  expect(main.permissions.filter(value => value.startsWith("allow-")).sort()).toEqual(names.map(name => "allow-" + name.replace(/_/g, "-")).sort());
});

test("console cannot invoke SSH, Git, updater, credential or window-creation commands", () => {
  expect(main.windows).toEqual(["main"]);
  expect(consoleCapability.windows).toEqual(["console-*"]);
  expect(consoleCapability.permissions.filter(value => value.startsWith("allow-")).sort()).toEqual([
    "allow-list-panels", "allow-list-panel-servers", "allow-get-panel-server-resources",
    "allow-send-panel-server-power-signal", "allow-get-panel-console-credentials",
    "allow-record-console-connection-event", "allow-export-console-logs",
  ].sort());
  expect(consoleCapability.permissions.some(value => /^(updater:|opener:|dialog:allow-open)/.test(value))).toBe(false);
});
