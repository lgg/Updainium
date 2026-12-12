import test from "node:test";
import assert from "node:assert/strict";
import { hasTrackedVersionUpdate, isReleaseBlocked, isVersionSkipped, validSkippedVersions, releaseIdentity } from "../src/lib/versionComparison.ts";
import { skipVersion, unskipVersion } from "../src/lib/updateChannels.ts";
import { isEligibleForUpdateAll } from "../src/lib/updateAll.ts";
import { createDownloadManager } from "../src/lib/downloadFlow.ts";
import { createBackup, restoreSources } from "../src/lib/backup.ts";
import { isValidTrackedSource } from "../src/lib/catalog.ts";

const fixture = { id: "app", repo: "github.com/owner/app", url: "https://github.com/owner/app", version: "v2.0.0", releaseTag: "v2.0.0",
  assetName: "app.exe", assetUrl: "https://github.com/owner/app/releases/download/v2.0.0/app.exe", checkedAt: "", error: "", hashVerified: true, releaseCheckSucceeded: true };

test("pins block individual and bulk updates and clearing the pin restores eligibility", () => {
  const pinned = { ...fixture, pinnedVersion: "v1.0.0" };
  assert.equal(isReleaseBlocked(pinned), true);
  assert.equal(hasTrackedVersionUpdate(pinned, "v1.0.0"), false);
  assert.equal(isEligibleForUpdateAll(pinned, { app: "v1.0.0" }), false);
  assert.equal(isEligibleForUpdateAll(fixture, { app: "v1.0.0" }), true);
  assert.equal(isReleaseBlocked({ ...fixture, pinnedVersion: "v2.0.0" }), false);
});

test("multiple exact skips preserve newer and distinct build-tag identities", () => {
  let source = skipVersion(fixture, "v2.0.0");
  source = skipVersion(source, "v3.0.0+build.1");
  assert.deepEqual(source.skippedVersions, ["v2.0.0", "v3.0.0+build.1"]);
  assert.equal(isReleaseBlocked(source), true);
  assert.equal(isVersionSkipped(source, "v3.0.0+build.2"), false);
  assert.equal(isReleaseBlocked({ ...source, version: "v4.0.0", releaseTag: "v4.0.0" }), false);
  assert.equal(isReleaseBlocked({ ...source, version: "display", releaseTag: "v3.0.0+build.1" }), true);
  assert.equal(releaseIdentity(source), "v2.0.0");
  assert.equal(isReleaseBlocked(unskipVersion(source, "v2.0.0")), false);
  assert.deepEqual(unskipVersion(source, "v2.0.0").skippedVersions, ["v3.0.0+build.1"]);
  assert.equal(isVersionSkipped({ skippedVersion: "2.0.0" }, "v2.0.0"), true);
});

test("download manager rejects a blocked asset before any native operation", async () => {
  const manager = createDownloadManager({ invoke: async () => { throw new Error("Must not invoke"); }, openPath: async () => { throw new Error("Must not open"); } });
  for (const source of [{ ...fixture, pinnedVersion: "v1.0.0" }, skipVersion(fixture, "v2.0.0")]) {
    const result = await manager.downloadAndOpen(source);
    assert.equal(result.ok, false);
    assert.match(result.error, /blocked/i);
    assert.equal(manager.getState(source.id).status, "idle");
  }
});

test("pin and skip settings validate and survive backup restore", () => {
  const source = { ...fixture, pinnedVersion: "v1.0.0", skippedVersions: ["v2.0.0", "v3.0.0"] };
  assert.equal(isValidTrackedSource(source), true);
  assert.equal(isValidTrackedSource({ ...source, pinnedVersion: "" }), false);
  assert.equal(validSkippedVersions(["v1", "v1"]), false);
  assert.equal(validSkippedVersions(["v1\n"]), false);
  const backup = createBackup({ sources: [source], backgroundEnabled: false }, false);
  const [restored] = restoreSources(backup, [], "replace");
  assert.equal(restored.pinnedVersion, source.pinnedVersion);
  assert.deepEqual(restored.skippedVersions, source.skippedVersions);
});

test("opaque installed tags compare through the same extraction rule or a matching installed asset mapping", async () => {
  const {hasTrackedVersionUpdate}=await import("../src/lib/versionComparison.ts");
  const source={version:"build-2.0.0",releaseTag:"build-2.0.0",normalizedVersion:"2.0.0",versionExtractionPattern:"(\\d+\\.\\d+\\.\\d+)",versionExtractionSource:"tag"};
  assert.equal(hasTrackedVersionUpdate(source,"build-1.0.0"),true);
  assert.equal(hasTrackedVersionUpdate({...source,versionExtractionSource:"asset"},"build-1.0.0"),false);
  assert.equal(hasTrackedVersionUpdate({...source,versionExtractionSource:"asset",installedNormalization:{tag:"build-1.0.0",version:"1.0.0",pattern:source.versionExtractionPattern,source:"asset"}},"build-1.0.0"),true);
});


test("editing exact skips does not narrow a legacy display-version skip",()=>{
  const legacy={...fixture,skippedVersion:"2.0.0"};
  const changed=skipVersion(legacy,"v3.0.0+build.1");
  assert.equal(changed.skippedVersion,"2.0.0");
  assert.equal(isVersionSkipped(changed,"v2.0.0+build.2"),true);
  const removed=unskipVersion(changed,"v3.0.0+build.1");
  assert.equal(removed.skippedVersion,"2.0.0");
  assert.equal(isVersionSkipped(removed,"v2.0.0"),true);
  assert.equal(isVersionSkipped(unskipVersion(removed,"2.0.0"),"v2.0.0"),false);
  assert.equal(isReleaseBlocked({...fixture,skippedVersions:"v3"}),true);
  assert.equal(isReleaseBlocked({...fixture,pinnedVersion:""}),true);
});
test("alternate release candidates cannot reuse another release's metadata",async()=>{
  const {isUpdateEligible,shouldConsiderRelease}=await import("../src/lib/updateChannels.ts");
  const source={...fixture,version:"build-2.0.0",releaseTag:"build-2.0.0",normalizedVersion:"2.0.0",versionExtractionPattern:"(\\d+\\.\\d+\\.\\d+)",versionExtractionSource:"tag"};
  const installed={app:"1.0.0"};
  assert.equal(isUpdateEligible(source,"build-3.0.0",installed),true);
  assert.equal(isUpdateEligible(source,"build-0.9.0",installed),false);
  assert.equal(isUpdateEligible({...source,versionExtractionSource:"asset"},"build-3.0.0",installed),false);
  assert.equal(isUpdateEligible({...fixture,releasePrerelease:true},"v3.0.0",installed),true);
  assert.equal(shouldConsiderRelease({...fixture,pinnedVersion:"v1.0.0"},"v2.0.0"),false);
});

test("numeric raw tags and matching asset-derived evidence precede display-version fallback",async()=>{
 const {comparableInstalledVersion,hasTrackedVersionUpdate}=await import("../src/lib/versionComparison.ts");
 const source={version:"2026.4.3",normalizedVersion:"4.3",versionExtractionPattern:"^2026\\.(\\d+\\.\\d+)$",versionExtractionSource:"tag"};
 assert.equal(comparableInstalledVersion(source,"2026.4.2"),"4.2");
 assert.equal(hasTrackedVersionUpdate(source,"2026.4.2"),true);
 assert.equal(comparableInstalledVersion(source,"4.2"),"4.2");
 const asset={...source,versionExtractionSource:"asset",installedNormalization:{tag:"2026.4.2",version:"4.2",pattern:source.versionExtractionPattern,source:"asset"}};
 assert.equal(comparableInstalledVersion(asset,"2026.4.2"),"4.2");
 assert.equal(comparableInstalledVersion(asset,"2026.4.3"),"4.3");
});
