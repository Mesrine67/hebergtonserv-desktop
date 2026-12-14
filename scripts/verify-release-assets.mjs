import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync, readdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const platforms = ["windows-x86_64", "windows-x86_64-msi", "windows-x86_64-nsis"];
const sha256 = bytes => createHash("sha256").update(bytes).digest("hex");
function single(assets, predicate) {
  const matches = assets.filter(predicate);
  assert.equal(matches.length, 1, "Expected exactly one matching asset");
  return matches[0];
}
export function checkedManifest(manifest, assets, tag, repository, readSignature, requireDirect = false, draftUrl = null) {
  const root = "https://github.com/" + repository + "/releases/";
  const draftPrefix = root + "tag/";
  let draftTag = null;
  if (draftUrl !== null) {
    assert(draftUrl.startsWith(draftPrefix), "Unexpected draft release URL");
    draftTag = draftUrl.slice(draftPrefix.length);
    assert(draftTag === tag || /^untagged-[a-f0-9]+$/.test(draftTag), "Unexpected draft release identity");
  }
  const downloadUrl = (asset, releaseTag) => root + "download/" + releaseTag + "/" + encodeURIComponent(asset.name);
  assert.equal("v" + manifest.version, tag, "Updater version mismatch");
  assert.deepEqual(Object.keys(manifest.platforms).sort(), [...platforms].sort());
  const msi = single(assets, asset => asset.name.endsWith(".msi"));
  const nsis = single(assets, asset => asset.name.endsWith("-setup.exe"));
  for (const platform of platforms) {
    const entry = manifest.platforms[platform];
    const candidates = platform.endsWith("-msi") ? [msi] : platform.endsWith("-nsis") ? [nsis] : [msi, nsis];
    const asset = single(candidates, asset => entry.url === asset.url || entry.url === asset.apiUrl || entry.url === downloadUrl(asset, tag));
    const expectedUrl = downloadUrl(asset, tag);
    assert(asset.url === expectedUrl || (draftTag && asset.url === downloadUrl(asset, draftTag)), "Unexpected public or draft download URL");
    assert(asset.apiUrl.startsWith("https://api.github.com/repos/" + repository + "/releases/assets/") &&
      /^[0-9]+$/.test(asset.apiUrl.split("/").pop()), "Unexpected asset API URL");
    const signatureAsset = single(assets, item => item.name === asset.name + ".sig");
    const signature = readSignature(signatureAsset.name).trim();
    assert(signature.length > 0 && entry.signature === signature, "Updater signature differs from uploaded signature");
    if (requireDirect) assert.equal(entry.url, expectedUrl, "Updater must use direct public downloads");
    entry.url = expectedUrl;
  }
}
export function checkChecksums(directory, assets) {
  assert.equal(assets.length, 8, "Expected eight release assets");
  const expected = new Set(assets.map(asset => asset.name));
  assert.equal(expected.size, 8, "Duplicate assets");
  assert(expected.has("SHA256SUMS.txt") && expected.has("latest.json") && expected.has("hebergtonserv-runner-manager.exe"));
  assert.equal(assets.filter(asset => asset.name.endsWith("-standalone-experimental.exe")).length, 1);
  assert.deepEqual(readdirSync(directory).sort(), [...expected].sort());
  const digests = new Map();
  for (const asset of assets) {
    assert(/^[A-Za-z0-9._-]+$/.test(asset.name), "Unsafe asset filename");
    const bytes = readFileSync(join(directory, asset.name));
    const hash = sha256(bytes);
    assert.equal(bytes.length, asset.size, "Uploaded size mismatch: " + asset.name);
    assert.equal("sha256:" + hash, asset.digest, "Uploaded digest mismatch: " + asset.name);
    if (asset.name !== "SHA256SUMS.txt") digests.set(asset.name, hash);
  }
  const lines = readFileSync(join(directory, "SHA256SUMS.txt"), "utf8").trim().split(/\r?\n/);
  assert.equal(lines.length, 7);
  for (const line of lines) {
    const match = /^([a-f0-9]{64})  ([A-Za-z0-9._-]+)$/.exec(line);
    assert(match && digests.get(match[2]) === match[1], "Invalid or duplicate checksum");
    digests.delete(match[2]);
  }
  assert.equal(digests.size, 0);
}
function main() {
  const [mode, tag, localDirectory] = process.argv.slice(2);
  assert(["normalize", "verify", "audit"].includes(mode) && /^v\d+\.\d+\.\d+$/.test(tag), "Usage: normalize|verify|audit vX.Y.Z [local-directory]");
  const repository = process.env.GITHUB_REPOSITORY || "Mesrine67/hebergtonserv-desktop";
  assert(/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(repository));
  const gh = args => execFileSync("gh", [...args, "--repo", repository], { encoding: "utf8", maxBuffer: 8 * 1024 * 1024 });
  const release = JSON.parse(gh(["release", "view", tag, "--json", "assets,tagName,isDraft,url"]));
  assert.equal(release.tagName, tag);
  if (mode !== "audit") {
    assert.equal(release.isDraft, true, "Only draft releases can be prepared");
    assert(!localDirectory, "Local override is audit-only");
  }
  const temporary = !localDirectory;
  const directory = temporary ? mkdtempSync(join(process.env.RELEASE_STAGING_DIR || tmpdir(), "verify-")) : resolve(localDirectory);
  try {
    if (temporary) {
      const args = ["release", "download", tag, "--dir", directory];
      if (mode === "normalize") args.push("--pattern", "latest.json", "--pattern", "*.sig");
      gh(args);
    }
    const manifestPath = join(directory, "latest.json");
    const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
    const before = JSON.stringify(manifest);
    checkedManifest(manifest, release.assets, tag, repository, name => readFileSync(join(directory, name), "utf8"), mode === "verify", release.isDraft ? release.url : null);
    if (mode === "normalize" && before !== JSON.stringify(manifest)) {
      writeFileSync(manifestPath, JSON.stringify(manifest, null, 2) + "\n");
      gh(["release", "upload", tag, manifestPath, "--clobber"]);
    }
    if (mode !== "normalize") checkChecksums(directory, release.assets);
    console.log("Verified " + mode + " for " + tag);
  } finally {
    if (temporary) rmSync(directory, { recursive: true, force: true });
  }
}
if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) main();
