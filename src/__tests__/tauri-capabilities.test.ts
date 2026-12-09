import { readFileSync } from "node:fs";
import { test, expect } from "vitest";

const read = (file: string) => readFileSync(file, "utf8");
const capability = (file: string) => JSON.parse(read(file)) as { windows: string[]; permissions: string[] };
const main = capability("src-tauri/capabilities/default.json");
const consoleCapability = capability("src-tauri/capabilities/console.json");

test("all custom IPC commands are declared and main has matching permissions", () => {
  const handlers = read("src-tauri/src/lib.rs").match(/\.invoke_handler\(tauri::generate_handler!\[([\s\S]*?)\]\)/)?.[1];
  expect(handlers).toBeTruthy();
  const names = handlers!.split(",").map(value => value.trim()).filter(Boolean).map(value => value.split("::").pop()!);
  const manifest = read("src-tauri/build.rs").match(/\.commands\(&\[([\s\S]*?)\]\)/)?.[1];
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
