import assert from "node:assert/strict";
import { test } from "node:test";
import { createHash } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkedManifest, checkChecksums } from "../verify-release-assets.mjs";
const repo = "example/app";
const tag = "v0.5.0";
function fixtures() {
  const names = ["App_0.5.0_x64_en-US.msi", "App_0.5.0_x64-setup.exe"];
  const assets = names.flatMap((name, i) => [name, name + ".sig"].map((n, j) => ({
    name: n, url: "https://github.com/" + repo + "/releases/download/" + tag + "/" + n,
    apiUrl: "https://api.github.com/repos/" + repo + "/releases/assets/" + (2*i+j+1),
  })));
  const entry = i => ({url: assets[2*i].apiUrl, signature: "signature-" + i});
  const manifest = { version: "0.5.0", platforms: {"windows-x86_64":entry(0), "windows-x86_64-msi":entry(0), "windows-x86_64-nsis":entry(1)} };
  const read = name => "signature-" + names.indexOf(name.slice(0,-4));
  return {assets, manifest, read};
}
test("canonical direct URLs match installer and unchanged signature", () => {
  const {assets, manifest, read} = fixtures();
  assert.throws(() => checkedManifest(structuredClone(manifest), assets, tag, repo, read, true));
  checkedManifest(manifest, assets, tag, repo, read);
  assert.equal(manifest.platforms["windows-x86_64-msi"].url, assets[0].url);
  assert.equal(manifest.platforms["windows-x86_64-nsis"].url, assets[2].url);
  assert.equal(manifest.platforms["windows-x86_64-nsis"].signature, "signature-1");
  checkedManifest(manifest, assets, tag, repo, read, true);
});
test("rejects mismatched signature, tag, installer or unrelated URL", () => {
  const {assets, manifest, read} = fixtures();
  assert.throws(() => checkedManifest(structuredClone(manifest), assets, "v0.5.1", repo, read));
  assert.throws(() => checkedManifest(structuredClone(manifest), assets, tag, repo, () => "wrong"));
  const wrong = structuredClone(manifest);
  wrong.platforms["windows-x86_64-msi"].url = assets[2].apiUrl;
  assert.throws(() => checkedManifest(wrong, assets, tag, repo, read));
  wrong.platforms["windows-x86_64-msi"].url = "https://example.com/installer";
  assert.throws(() => checkedManifest(wrong, assets, tag, repo, read));
});
test("eight uploaded hashes and seven checksums detect modified asset", () => {
  const directory = mkdtempSync(join(tmpdir(), "release-fixtures-"));
  try {
    const {assets} = fixtures();
    const names = [...assets.map(a => a.name), "latest.json", "hebergtonserv-runner-manager.exe", "app-standalone-experimental.exe"];
    const metadata = [];
    const lines = [];
    const write = (name, value) => {
      const bytes = Buffer.from(value);
      writeFileSync(join(directory, name), bytes);
      const digest = createHash("sha256").update(bytes).digest("hex");
      metadata.push({name, size:bytes.length, digest:"sha256:"+digest});
      return digest;
    };
    for (const name of names) lines.push(write(name, "fixture "+name)+"  "+name);
    write("SHA256SUMS.txt", lines.join("\n")+"\n");
    checkChecksums(directory, metadata);
    writeFileSync(join(directory, "latest.json"), "modified");
    assert.throws(() => checkChecksums(directory, metadata));
  } finally { rmSync(directory, {recursive:true, force:true}); }
});

test("draft download URLs normalize to the final tag and verify before publication", () => {
  const {assets, manifest, read} = fixtures();
  const slug = "untagged-d608127b5341c051df76";
  const draftUrl = "https://github.com/" + repo + "/releases/tag/" + slug;
  for (const asset of assets) asset.url = asset.url.replace("/download/" + tag + "/", "/download/" + slug + "/");
  assert.throws(() => checkedManifest(structuredClone(manifest), assets, tag, repo, read));
  checkedManifest(manifest, assets, tag, repo, read, false, draftUrl);
  assert.equal(manifest.platforms["windows-x86_64-msi"].url, assets[0].url.replace(slug, tag));
  checkedManifest(manifest, assets, tag, repo, read, true, draftUrl);
  assert.throws(() => checkedManifest(manifest, assets, tag, repo, read, true, "https://github.com/other/app/releases/tag/" + slug));
  assert.throws(() => checkedManifest(manifest, assets, tag, repo, read, true, "https://github.com/" + repo + "/releases/tag/untagged-abc"));
  assert.throws(() => checkedManifest(manifest, assets, tag, repo, () => "wrong", true, draftUrl));
});
