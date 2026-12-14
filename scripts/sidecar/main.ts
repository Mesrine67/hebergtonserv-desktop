// Standalone experiment only; not registered with Tauri or bundled in releases.
import { once } from "node:events";
import { FrameReader } from "./framing";
import type { Reply } from "./protocol";

const reader = new FrameReader();
async function writeReply(reply: Reply) {
  if (!process.stdout.write(JSON.stringify(reply) + "\n")) {
    await once(process.stdout, "drain");
  }
}

for await (const chunk of process.stdin) {
  for (const reply of reader.push(chunk)) await writeReply(reply);
}
const trailing = reader.finish();
if (trailing) await writeReply(trailing);
