import test from "node:test";
import assert from "node:assert/strict";
import { selectReleaseAsset } from "../src/lib/releaseCheck.ts";
import { createDownloadManager } from "../src/lib/downloadFlow.ts";
import { isValidTrackedSource } from "../src/lib/catalog.ts";
import { createBackup, restoreSources } from "../src/lib/backup.ts";
import { resolveInstalledForSource } from "../src/lib/updateAll.ts";

const directory = "D:\\Portable\\WebTorrent";
const source = { id: "portable-1", repo: "webtorrent/webtorrent-desktop", url: "https://github.com/webtorrent/webtorrent-desktop",
  version: "v0.24.0", assetName: "WebTorrent-v0.24.0-win.zip", assetUrl: "https://example.com/app.zip",
  checkedAt: "", error: "", portableDirectory: directory, portableExecutable: "WebTorrent.exe" };
const platform = { os: "windows", arch: "x86_64" };
const assets = ["WebTorrent-v0.24.0-linux-x64.zip", "WebTorrent-v0.24.0-darwin.zip", "WebTorrent-v0.24.0-win.zip", "WebTorrentSetup.exe"]
  .map(name => ({ name, browser_download_url: "https://example.com/" + name }));

test("portable ZIP selection prefers Windows over Linux/macOS and installer", () => {
  assert.equal(selectReleaseAsset(source, assets, platform)?.name, source.assetName);
  assert.equal(selectReleaseAsset(source, assets.filter(a => a.name !== source.assetName), platform), undefined);
  assert.equal(selectReleaseAsset(source, assets, { ...platform, os: "linux" }), undefined);
  assert.equal(selectReleaseAsset({ ...source, assetPattern: "^WebTorrent-v.*-win\\.zip$" }, assets, platform)?.name, source.assetName);
});

test("portable downloads use the install command, not the system archive opener", async () => {
  const calls = [];
  const digest = "a".repeat(64);
  const manager = createDownloadManager({
    invoke: async (command, args) => {
      calls.push([command, args]);
      if (command === "download_release_asset_resilient") return { path: "C:\\Cache\\app.zip", sha256: digest, verified: true };
      if (command === "portable_install") return { version: source.version, executable: directory + "\\WebTorrent.exe", rollback: false };
      throw Error("Unexpected command " + command);
    },
    openPath: async () => assert.fail("archive should not be opened"),
  });
  const result = await manager.downloadAndOpen(source);
  assert.equal(result.ok, true);
  assert.equal(manager.getState(source.id).status, "completed");
  assert.deepEqual(calls.map(c => c[0]), ["download_release_asset_resilient", "portable_install"]);
  assert.deepEqual(calls[1][1], { directory, sourceId: source.id, path: "C:\\Cache\\app.zip", version: source.version, sha256: digest, executable: "WebTorrent.exe" });
});

test("portable install errors fail without retrying extraction or opening archive", async () => {
  let installations = 0;
  const manager = createDownloadManager({
    invoke: async command => {
      if (command === "download_release_asset_resilient") return { path: "app.zip", sha256: "a".repeat(64), verified: false };
      if (command === "portable_install") { installations++; throw Error("conflicting user data"); }
      throw Error("Unexpected command");
    },
    openPath: async () => assert.fail("archive should not be opened"),
  });
  const result = await manager.downloadAndOpen(source);
  assert.equal(result.ok, false);
  assert.match(result.error, /conflicting user data/);
  assert.equal(installations, 1);
  assert.equal(manager.getState(source.id).status, "error");
});

test("portable source rejects an installer without downloading it", async () => {
  const manager = createDownloadManager({ invoke: async () => assert.fail(), openPath: async () => assert.fail() });
  assert.equal((await manager.downloadAndOpen({ ...source, assetName: "setup.exe" })).ok, false);
});

test("portable fields survive validation and backup restore; versions are local", () => {
  assert.equal(isValidTrackedSource(source), true);
  assert.equal(isValidTrackedSource({ ...source, portableDirectory: 10 }), false);
  const backup = createBackup({ sources: [source], backgroundEnabled: false }, false);
  const [restored] = restoreSources(backup, [], "replace");
  assert.equal(restored.portableDirectory, directory);
  assert.equal(restored.portableExecutable, source.portableExecutable);
  assert.equal(resolveInstalledForSource({ ...source, lastKnownInstalledVersion: "v0.1.0", installedVersionSource: "manual" }, {}), null);
  assert.equal(resolveInstalledForSource(source, { [source.id]: "v0.2.0" }), "v0.2.0");
});
