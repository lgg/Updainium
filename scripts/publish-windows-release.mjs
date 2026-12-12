import { readFile, readdir, lstat } from "node:fs/promises";
import { createHash } from "node:crypto";
import { join } from "node:path";
import assert from "node:assert/strict";
import {validateRequest,inspectCandidate,mergeVerified,verifyMerged,validateArtifactProof,verifyCheckout,root} from "./release-gate.mjs";
import {execFileSync} from "node:child_process";

const repo = process.env.GITHUB_REPOSITORY;
const sha = process.env.GITHUB_SHA;
const token = process.env.GH_TOKEN;
assert.equal(repo, "lgg/Updainium");
assert.equal(process.env.GITHUB_REF, "refs/heads/develop/v1.8.0-core-management");
assert.match(sha ?? "", /^[0-9a-f]{40}$/);
assert.ok(token, "Missing scoped release token");
const request = JSON.parse(await readFile(".github/release-request.json", "utf8"));
const tag = request.tag;
const version = JSON.parse(await readFile("package.json", "utf8")).version;
const lock = JSON.parse(await readFile("package-lock.json","utf8"));
const tauri = JSON.parse(await readFile("src-tauri/tauri.conf.json","utf8"));
const cargo = await readFile("src-tauri/Cargo.toml","utf8");
const cargoLock = await readFile("src-tauri/Cargo.lock","utf8");
assert.equal(lock.version,version);assert.equal(lock.packages[""].version,version);assert.equal(tauri.version,version);
for(const manifest of [cargo,cargoLock])assert.equal(manifest.match(/(?:^|\n)name = "updainium"\nversion = "([^"]+)"/)?.[1],version);
validateRequest(request,version);
const git=(...args)=>execFileSync("git",args,{encoding:"utf8"}).trim();
const localTree=verifyCheckout(git,sha);
const zip = `Updainium_${version}_x64_portable.zip`;
async function api(path, { method = "GET", json, bytes, optional = false, upload = false } = {}) {
  const host = upload ? "https://uploads.github.com" : "https://api.github.com";
  const response = await fetch(host + path, {
    method, redirect: "error", signal: AbortSignal.timeout(180000),
    headers: {
      Authorization: `Bearer ${token}`,
      Accept: "application/vnd.github+json",
      "X-GitHub-Api-Version": "2022-11-28",
      "User-Agent": "Updainium-github-hosted-release",
      ...(bytes ? { "Content-Type": "application/octet-stream" } : json ? { "Content-Type": "application/json" } : {})
    },
    body: bytes ?? (json ? JSON.stringify(json) : undefined)
  });
  if (optional && response.status === 404) return null;
  if (!response.ok) throw Error(`GitHub API ${method} ${response.status}: ${path}`);
  return response.status === 204 ? null : response.json();
}
async function releasesForTag() {
  const matches = [];
  for (let page=1; page<=20; page++) {
    const rows = await api(root + `/releases?per_page=100&page=${page}`);
    matches.push(...rows.filter(r => r.tag_name === tag));
    if (rows.length < 100) return matches;
  }
  throw Error("Release listing exceeded safety budget");
}
const tagPath = root + "/git/ref/tags/" + tag;
async function verifyTag(allowMissing,mergeSha){
 const ref=await api(tagPath,{optional:allowMissing});
 if(ref){assert.equal(ref.object.type,"commit");assert.equal(ref.object.sha,mergeSha,"Existing tag points to another commit");}
 else assert.ok(allowMissing,"Release tag missing");
 return ref;
}
const preflight=process.argv[2]==="--preflight";
if(preflight){
 const current=await inspectCandidate(api,request,sha,localTree,{allowMerged:true});
 const existing=await releasesForTag();
 assert.ok(existing.length<=1,"Ambiguous release");
 if(current.merged){
  if(existing[0]){
   assert.equal(existing[0].target_commitish,current.merged,"Existing release has another target");
   assert.equal(existing[0].draft,true,"Release already public; verify read-only instead of rebuilding");
  }
  await verifyTag(true,current.merged);
 }else{
  assert.equal(existing.length,0,"Release already exists before merge");
  assert.equal(await api(tagPath,{optional:true}),null,"Tag already exists before merge");
 }
 console.log("Verified release request identity and base; no mutations performed.");
 process.exit(0);
}
const dir = process.argv[2];
assert.ok(dir, "Missing candidate directory");
assert.deepEqual((await readdir(dir)).sort(), [zip, "SHA256SUMS"].sort());
const fileNames = [zip, "SHA256SUMS"];
const files = new Map();
for (const name of fileNames) {
  const path = join(dir, name);
  const info = await lstat(path);
  assert.ok(info.isFile() && info.size > 0 && info.size <= 256 * 1024 * 1024);
  const bytes = await readFile(path);
  files.set(name, { bytes, digest: createHash("sha256").update(bytes).digest("hex") });
}
assert.equal(files.get("SHA256SUMS").bytes.toString("utf8").trim(), `${files.get(zip).digest}  ${zip}`);

validateArtifactProof(files,zip,process.env);
assert.equal(localTree,process.env.VERIFIED_TREE);
const candidate=await inspectCandidate(api,request,sha,localTree,{allowMerged:true});
if(!candidate.merged){
 assert.equal((await releasesForTag()).length,0,"Refusing to merge over an existing release");
 assert.equal(await api(tagPath,{optional:true}),null,"Refusing to merge over an existing tag");
}
const mergeSha=await mergeVerified(api,request,sha,localTree);
await verifyTag(true,mergeSha);
const existing = await releasesForTag();
assert.ok(existing.length <= 1, "Ambiguous releases");
let release = existing[0];
if (release) {
  assert.equal(release.target_commitish, mergeSha, "Existing release belongs to another commit");
  assert.equal(release.prerelease,false);
} else {
  release = await api(root + "/releases", { method:"POST", json:{
    tag_name:tag, target_commitish:mergeSha, name:"Updainium 2.0.1 — Windows x64 Portable",
    body:"Windows x64 portable ZIP (GUI + CLI) only. Adds shared catalogs, theme management, library and safety improvements. Extract into a separate directory and keep the updainium.portable marker beside both executables. Verify SHA256SUMS before running. Windows binaries are not Authenticode-signed. Native macOS/Linux builds remain deferred. Published from the verified merged tree of PR #20; see the roadmap and release documentation.",
    draft:true, prerelease:false
  }});
}
async function assets() {
  const rows = await api(root + `/releases/${release.id}/assets?per_page=100`);
  assert.ok(rows.length < 100, "Too many assets");
  return rows;
}
function verifyAsset(row, publicRelease=false) {
  const file = files.get(row.name);
  assert.ok(file, "Unexpected release asset");
  assert.equal(row.state, "uploaded");
  assert.equal(row.size, file.bytes.length);
  assert.equal(row.digest, "sha256:" + file.digest, "Remote SHA-256 mismatch");
  if(publicRelease)assert.equal(row.browser_download_url,"https://github.com/"+repo+"/releases/download/"+tag+"/"+encodeURIComponent(row.name));
}
if(release.draft===false){
 const uploaded=await assets();
 assert.deepEqual(uploaded.map(a=>a.name).sort(),[...fileNames].sort());
 uploaded.forEach(row=>verifyAsset(row,true));
 await verifyTag(false,mergeSha);
 await verifyMerged(api,sha,localTree,request.baseSha,mergeSha);
 assert.equal((await api(root+"/releases/latest")).id,release.id,"Existing release is not the latest public stable release");
 console.log("Existing public release verified without mutation: "+release.html_url);
 process.exit(0);
}
assert.equal(release.draft,true);
for (const row of await assets()) verifyAsset(row);
for (const name of fileNames) {
  if ((await assets()).some(a => a.name === name)) continue;
  const row = await api(root + `/releases/${release.id}/assets?name=${encodeURIComponent(name)}`, { method:"POST", bytes:files.get(name).bytes, upload:true });
  verifyAsset(row);
}
const uploaded = await assets();
assert.deepEqual(uploaded.map(a=>a.name).sort(), fileNames.sort());
uploaded.forEach(row=>verifyAsset(row));
await verifyMerged(api,sha,localTree,request.baseSha,mergeSha);
if (!(await verifyTag(true,mergeSha))) {
  await api(root + "/git/refs", { method:"POST", json:{ref:"refs/tags/"+tag,sha:mergeSha} });
}
await verifyTag(false,mergeSha);
await verifyMerged(api,sha,localTree,request.baseSha,mergeSha);
const published = await api(root + `/releases/${release.id}`, { method:"PATCH", json:{draft:false, prerelease:false, make_latest:"true"} });
assert.equal(published.draft, false);
assert.equal(published.prerelease, false);
await verifyTag(false,mergeSha);
assert.equal(published.tag_name,tag);
const readback=await api(root+"/releases/tags/"+tag);
assert.equal(readback.id,published.id);
assert.equal(readback.draft,false);
assert.equal(readback.prerelease,false);
assert.deepEqual((await assets()).map(a=>a.name).sort(),[...fileNames].sort());
(await assets()).forEach(row=>verifyAsset(row,true));
const latest=await api(root+"/releases/latest");
assert.equal(latest.id,published.id,"Stable release is not the latest public release");
console.log("Published " + published.html_url);
