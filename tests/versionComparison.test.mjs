import test from "node:test";
import assert from "node:assert/strict";
import {
  extractVersionNumbers,
  resolveInstalledVersion,
  hasUpdate,
  versionsEqual,
  isInstalledVersionCurrent,
  getReleaseChannel,
  compareVersions,
  hasTrackedVersionUpdate,
} from "../src/lib/versionComparison.ts";

test("extractVersionNumbers handles dotted and spaced versions", () => {
  assert.deepEqual(extractVersionNumbers("v1.2.3"), [1, 2, 3]);
  assert.deepEqual(extractVersionNumbers("2026.11.20"), [2026, 11, 20]);
  assert.equal(extractVersionNumbers("no digits"), null);
});

test("resolveInstalledVersion prefers manual versions over detected ones", () => {
  const source = {
    id: "app",
    version: "2.0.0",
    lastKnownInstalledVersion: "1.5.0",
    installedVersionSource: "manual",
  };
  assert.equal(resolveInstalledVersion(source, "1.9.0"), "1.5.0");
  assert.equal(resolveInstalledVersion({ ...source, installedVersionSource: "detected" }, "1.9.0"), "1.9.0");
  assert.equal(resolveInstalledVersion({ ...source, installedVersionSource: undefined, lastKnownInstalledVersion: undefined }, null), null);
});

test("hasUpdate compares numeric version parts", () => {
  assert.equal(hasUpdate("1.2.3", "1.2.4"), true);
  assert.equal(hasUpdate("1.2.3", "1.2.3"), false);
  assert.equal(hasUpdate("1.2.3", "1.1.9"), false);
  assert.equal(hasUpdate("1.2", "1.2.1"), true);
  assert.equal(hasUpdate("", "1.0.0"), false);
  assert.equal(hasUpdate("1.0.0", ""), false);
});

test("versionsEqual and isInstalledVersionCurrent handle missing values", () => {
  assert.equal(versionsEqual("1.2.3", "v1.2.3"), true);
  assert.equal(versionsEqual("1.2.3", "1.2.4"), false);
  assert.equal(isInstalledVersionCurrent("1.2.3", "1.2.3"), true);
  assert.equal(isInstalledVersionCurrent("", "1.2.3"), false);
});

test("getReleaseChannel classifies stable and pre-release versions", () => {
  assert.equal(getReleaseChannel("v1.2.3"), "stable");
  assert.equal(getReleaseChannel("1.2.3"), "stable");
  assert.equal(getReleaseChannel("v1.2.3-beta.1"), "pre-release");
  assert.equal(getReleaseChannel("v1.2.3-alpha"), "pre-release");
  assert.equal(getReleaseChannel("v1.2.3-rc.2"), "pre-release");
  assert.equal(getReleaseChannel("v1.2.3-nightly.20261120"), "pre-release");
  assert.equal(getReleaseChannel("v1.2.3-canary"), "canary");
});

test("hasUpdate does not offer canary to a pre-release installed channel", () => {
  assert.equal(hasUpdate("v1.0.0-beta.1", "v1.0.0-canary", "pre-release", "canary"), false);
  assert.equal(hasUpdate("v1.0.0-beta.1", "v1.0.1-beta.2", "pre-release", "pre-release"), true);
});

test("hasUpdate does not offer pre-release to a stable installed channel", () => {
  assert.equal(hasUpdate("v1.2.3", "v1.2.4-beta.1", "stable", "pre-release"), false);
});

test("tracked channels permit opt-in pre-releases and ignore build metadata", async () => {
  const { hasTrackedVersionUpdate } = await import("../src/lib/versionComparison.ts");
  assert.equal(versionsEqual("v1.2.3+build.2", "1.2.3+build.9"), true);
  assert.equal(versionsEqual("nightly", "unknown"), false);
  assert.equal(hasUpdate("nightly", "1.2.3"), false);
  assert.equal(hasTrackedVersionUpdate({version:"v1.3.0-beta.1", updateChannel:"pre-release"}, "v1.2.3"), true);
  assert.equal(hasTrackedVersionUpdate({version:"v1.3.0-beta.1", updateChannel:"stable"}, "v1.2.3"), false);
  assert.equal(hasTrackedVersionUpdate({version:"v1.3.0", releaseCheckSucceeded:false}, "v1.2.3"), false);
});

test("prerelease progression follows alpha, beta, rc and stable ordering",()=>{
  const versions=["v1.0.0-alpha.1","v1.0.0-alpha.2","v1.0.0-beta.1","v1.0.0-rc.1","v1.0.0"];
  for(let i=1;i<versions.length;i++){
    assert.equal(compareVersions(versions[i-1],versions[i]),-1);
    assert.equal(compareVersions(versions[i],versions[i-1]),1);
    assert.equal(hasTrackedVersionUpdate({version:versions[i],updateChannel:"pre-release"},versions[i-1]),true);
  }
  assert.equal(compareVersions("1.0.0-beta.9","1.0.0-beta.10"),-1);
  assert.equal(compareVersions("1.0.0-beta.1","1.0.0-beta.z"),-1);
});
test("large numeric prerelease identifiers are not rounded into equality",()=>{
  const left="1.0.0-beta.9007199254740992",right="1.0.0-beta.9007199254740993";
  assert.equal(compareVersions(left,right),-1);
  assert.equal(compareVersions(right,left),1);
  assert.equal(versionsEqual(left,right),false);
  assert.equal(hasTrackedVersionUpdate({version:right,updateChannel:"beta"},left),true);
});

test("numeric core comparison preserves arbitrary precision, trailing zeros and unknown order",()=>{
  assert.equal(compareVersions("4.0.0.8","4.0.0.9"),-1);
  assert.equal(compareVersions("V7","7.0.0"),0);
  assert.equal(compareVersions("1.9007199254740992","1.9007199254740993"),-1);
  assert.equal(compareVersions("1.2.3.4.5","1.2.3.4.6"),-1);
  assert.ok(Number.isNaN(compareVersions("build-123","build-124")));
  assert.equal(hasUpdate("nightly","1.2"),false);
  assert.equal(versionsEqual("nightly","nightly"),true);
});

test("malformed numeric or opaque version text cannot prove an installed match",()=>{
 for(const bad of ["1.2\n","1.2\u0085","1.2\u0000","1.2\ud800","é".repeat(513)]){
   assert.ok(Number.isNaN(compareVersions(bad,"1.2")));
   assert.equal(versionsEqual(bad,bad),false);
   assert.equal(versionsEqual(bad,"1.2"),false);
 }
 assert.equal(versionsEqual(" 1.2 ","v1.2"),true);
});

test("shared semantic prerelease precedence is independent of channel eligibility",async()=>{
 const {readFileSync}=await import("node:fs");
 const cases=JSON.parse(readFileSync(new URL("./fixtures/prerelease-precedence.json",import.meta.url),"utf8"));
 for(const [a,b,order] of cases){
  assert.equal(compareVersions(a,b),order,`${a} vs ${b}`);
  assert.equal(compareVersions(b,a),order===0?0:-order,`${b} vs ${a}`);
 }
 assert.equal(hasUpdate("1.0.0-beta","1.0.0-canary","pre-release","canary"),false);
 assert.equal(hasTrackedVersionUpdate({version:"1.0.0-canary",updateChannel:"pre-release"},"1.0.0-beta"),true);
});
