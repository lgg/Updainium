import test from "node:test";
import assert from "node:assert/strict";
import { selectReleaseAsset } from "../src/lib/releaseCheck.ts";
import { createDownloadManager } from "../src/lib/downloadFlow.ts";
import { isValidTrackedSource } from "../src/lib/catalog.ts";
import { createBackup, restoreSources } from "../src/lib/backup.ts";
import { resolveInstalledForSource, isEligibleForUpdateAll } from "../src/lib/updateAll.ts";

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
  assert.deepEqual(calls[1][1], { directory, sourceId: source.id, sourceUrl: source.url, path: "C:\\Cache\\app.zip", version: source.version, sha256: digest, executable: "WebTorrent.exe", assetName: source.assetName, assetUrl: source.assetUrl, expectedSha256: null, historical: false });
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

test("portable fields stay local across backups and matching catalog replacement", () => {
  assert.equal(isValidTrackedSource(source), true);
  assert.equal(isValidTrackedSource({ ...source, portableDirectory: 10 }), false);
  const backup = createBackup({ sources: [source], backgroundEnabled: false }, false);
  const [restored] = restoreSources(backup, [], "replace");
  assert.equal(restored.portableDirectory, undefined);
  assert.equal(restored.portableExecutable, undefined);
  const [sameMachine] = restoreSources(backup, [source], "replace");
  assert.equal(sameMachine.portableDirectory, directory);
  assert.equal(sameMachine.portableExecutable, source.portableExecutable);
  assert.equal(sameMachine.id, source.id);
  assert.equal(resolveInstalledForSource({ ...source, lastKnownInstalledVersion: "v0.1.0", installedVersionSource: "manual" }, {}), null);
  assert.equal(resolveInstalledForSource(source, { [source.id]: "v0.2.0" }), "v0.2.0");
});

test("portable asset selection rejects ambiguous and auxiliary ZIP files", () => {
  const zip = name => ({ name, browser_download_url: "https://example.com/" + name });
  assert.equal(selectReleaseAsset(source, [zip("app-linux.zip"), zip("source.zip"), zip("app-symbols-win.zip")], platform), undefined);
  assert.equal(selectReleaseAsset(source, [zip("app.zip"), zip("another.zip")], platform), undefined);
  assert.equal(selectReleaseAsset(source, [zip("app.zip"), zip("app-win-arm64.zip")], platform), undefined);
  assert.equal(selectReleaseAsset(source, [zip("app.zip"), zip("app-win-arm64.zip")], {...platform,arch:"aarch64"})?.name, "app-win-arm64.zip");
  assert.equal(selectReleaseAsset({...source,assetPattern:"app.zip",assetPatternMode:"exact"}, [zip("app.zip"), zip("app-win-arm64.zip")], platform)?.name, "app.zip");
  assert.equal(selectReleaseAsset(source, [zip("app.zip"), zip("app-symbols.zip")], platform)?.name, "app.zip");
  for(const name of ["app-win-checksum.zip","app-win-sha256.zip","app-win-signature.zip","app-win-license.zip","app-win-readme.zip"]){
    assert.equal(selectReleaseAsset(source,[zip(name)],platform),undefined);
    assert.equal(selectReleaseAsset(source,[zip("app.zip"),zip(name)],platform)?.name,"app.zip");
  }
});

test("published hashes permit portable batch updates but failed checks do not", () => {
  const installed = { [source.id]: "v0.1.0" };
  const pending = { ...source, sha256: "a".repeat(64), verificationStatus: "pending" };
  assert.equal(isEligibleForUpdateAll(pending, installed), true);
  assert.equal(isEligibleForUpdateAll({ ...pending, hashVerified: false }, installed), false);
  assert.equal(isEligibleForUpdateAll({ ...pending, verificationStatus: "failed" }, installed), false);
  assert.equal(isEligibleForUpdateAll(source, installed), false);
});

test("a failed published checksum cannot reach portable installation", async () => {
  const manager = createDownloadManager({
    invoke: async command => {
      if (command === "download_release_asset_resilient") return { path: "app.zip", sha256: "b".repeat(64), verified: false };
      assert.fail("unexpected " + command);
    },
    openPath: async () => assert.fail(),
  });
  const result = await manager.downloadAndOpen({ ...source, sha256: "a".repeat(64) });
  assert.equal(result.ok, false);
  assert.equal(result.source.verificationStatus, "failed");
});

test("cancelled download does not install a late-arriving ZIP", async () => {
  let finish, started;
  const ready = new Promise(resolve => { started = resolve; });
  const calls = [];
  const manager = createDownloadManager({
    invoke: async command => {
      calls.push(command);
      if (command === "download_release_asset_resilient") return new Promise(resolve => { finish = resolve; started(); });
      if (command === "cancel_download") return true;
      assert.fail("unexpected " + command);
    },
    openPath: async () => assert.fail(),
  });
  const pending = manager.downloadAndOpen(source);
  await ready;
  try {
    await manager.cancel(source.id);
    assert.equal(manager.getState(source.id).status, "cancelling");
  } finally {
    finish({ path: "app.zip", sha256: "a".repeat(64), verified: false });
    await pending;
  }
  assert.equal((await pending).ok, false);
  assert.equal(manager.getState(source.id).status, "idle");
  assert.deepEqual(calls, ["download_release_asset_resilient", "cancel_download"]);
});

test("cancel during portable preflight never starts a native transfer", async () => {
  let finish, started;
  const ready = new Promise(resolve => { started = resolve; });
  const manager = createDownloadManager({
    validateBeforeMutation: async () => new Promise(resolve => { finish = resolve; started(); }),
    invoke: async command => assert.fail("unexpected " + command),
    openPath: async () => assert.fail(),
  });
  const pending = manager.downloadAndOpen(source);
  await ready;
  try {
    await manager.cancel(source.id);
    assert.equal(manager.getState(source.id).status, "cancelling");
  } finally {
    finish();
    await pending;
  }
  assert.equal((await pending).ok, false);
  assert.equal(manager.getState(source.id).status, "idle");
});

test("installation cannot be cancelled or restarted during the directory swap", async () => {
  let finish, started;
  const ready = new Promise(resolve => { started = resolve; });
  const manager = createDownloadManager({
    invoke: async command => {
      if (command === "download_release_asset_resilient") return { path: "app.zip", sha256: "a".repeat(64), verified: false };
      if (command === "portable_install") return new Promise(resolve => { finish = resolve; started(); });
      assert.fail("unexpected " + command);
    },
    openPath: async () => assert.fail(),
  });
  const pending = manager.downloadAndOpen(source);
  await ready;
  await manager.cancel(source.id);
  await manager.pause(source.id);
  assert.equal(manager.getState(source.id).status, "installing");
  assert.equal((await manager.downloadAndOpen(source)).ok, false);
  finish({ version: source.version, executable: directory + "\\WebTorrent.exe" });
  assert.equal((await pending).ok, true);
});


test("self tracking downloads a ZIP without invoking the portable installer", async () => {
  const calls = [];
  const digest = "a".repeat(64);
  const manager = createDownloadManager({
    invoke: async (command) => {
      calls.push(command);
      if (command === "download_release_asset_resilient") return { path: "C:\\Cache\\app.zip", sha256: digest, verified: true };
      assert.fail("Unexpected command " + command);
    },
    openPath: async (path) => { calls.push(path); },
  });
  const result = await manager.downloadAndOpen({ ...source, sha256: digest }, { downloadOnly: true });
  assert.equal(result.ok, true);
  assert.deepEqual(calls, ["download_release_asset_resilient"]);
  assert.equal(result.source.downloadPath, "C:\\Cache\\app.zip");
});


test("standalone EXE requires an explicit managed format and reviewed executable name", async () => {
  const calls=[];
  const manager=createDownloadManager({invoke:async(command,args)=>{
    calls.push(command);
    if(command==="download_release_asset_resilient")return {path:"C:/Cache/ContextMenuManager.exe",sha256:"a".repeat(64),verified:true};
    if(command==="portable_install"){assert.equal(args.assetName,"ContextMenuManager.exe");return {version:"4.0.0.9",executable:"D:/Portable/ContextMenuManager.exe"};}
    assert.fail(command);
  },openPath:async()=>assert.fail("standalone must not execute installer")});
  const app={...source,version:"4.0.0.9",assetName:"ContextMenuManager.exe",assetExtension:".exe",portableExecutable:"ContextMenuManager.exe"};
  for(const s of [{...app,assetExtension:undefined},{...app,portableExecutable:""},{...app,assetName:"ContextMenuManager-setup.exe"}]){
    assert.equal((await manager.downloadAndOpen(s)).ok,false);
  }
  assert.deepEqual(calls,[]);
  assert.equal((await manager.downloadAndOpen(app)).ok,true);
  assert.deepEqual(calls,["download_release_asset_resilient","portable_install"]);
});
