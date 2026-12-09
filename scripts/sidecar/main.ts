// Standalone experiment only; not registered with Tauri or bundled in releases.
import { createInterface } from "node:readline";
import { dispatch } from "./protocol";
const input = createInterface({input: process.stdin, crlfDelay: Infinity});
for await (const line of input) {
  const response = JSON.stringify(dispatch(line)) + "\n";
  if (!process.stdout.write(response)) await new Promise<void>(resolve => process.stdout.once("drain", resolve));
}
