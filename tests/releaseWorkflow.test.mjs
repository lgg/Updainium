import test from "node:test";
import assert from "node:assert/strict";
import {cargoPackageVersion,stableVersion} from "../scripts/release-gate.mjs";
import {readFileSync,readdirSync} from "node:fs";
const read=path=>readFileSync(new URL("../"+path,import.meta.url),"utf8").replaceAll("\r\n","\n");
const audit=read(".github/workflows/audit-candidate.yml"),release=read(".github/workflows/release-candidate.yml");
const sections=body=>Object.fromEntries([...body.slice(body.indexOf("\njobs:\n")).matchAll(/^  ([a-z]+):\n([\s\S]*?)(?=^  [a-z]+:\n|(?![\s\S]))/gm)].map(([,name,value])=>[name,value]));
const jobs=sections(audit),publisher=sections(release);
test("release manifests stay synchronized without pinning a specific release",()=>{
 const pkg=JSON.parse(read("package.json")),lock=JSON.parse(read("package-lock.json")),tauri=JSON.parse(read("src-tauri/tauri.conf.json"));
 assert.match(pkg.version,stableVersion);assert.equal(lock.version,pkg.version);assert.equal(lock.packages[""].version,pkg.version);assert.equal(tauri.version,pkg.version);
 for(const path of ["src-tauri/Cargo.toml","src-tauri/Cargo.lock"])assert.equal(cargoPackageVersion(read(path)),pkg.version);
 const windowsFeatures=read("src-tauri/Cargo.toml").split("\n").find(line=>line.startsWith("windows-sys = "));
 assert.ok(windowsFeatures);assert.doesNotMatch(windowsFeatures, /","/, "Tauri CLI would rewrite Cargo.toml");
});
test("one read-only Windows producer, independent gates and resumable artifact handoff",()=>{
 assert.deepEqual(Object.keys(jobs),["preflight","security","frontend","native","build","package","integration"]);
 assert.match(audit,/branches: \[audit\/fix-29, 'release\/v\*'\]/);
 assert.match(audit,/paths: \[\.github\/audit-ci-request\.json\]/);
 assert.match(audit,/\[verify audit candidate\]/);
 assert.match(jobs.preflight,/\$request\.schema -ne 1/);
 assert.match(jobs.preflight,/\$request\.sourceSha -cne \$parent -or \$parent -cne \$env:REQUEST_PARENT/);
 assert.match(jobs.preflight,/\$paths\.Count -ne 1 -or \$paths\[0\] -cne '\.github\/audit-ci-request\.json'/);
 assert.match(jobs.preflight,/\$env:GITHUB_REF -cne \('refs\/heads\/release\/v' \+ \$version\)/);
 assert.match(jobs.preflight,/ci-evidence\.mjs plan/);
 assert.deepEqual([...audit.matchAll(/^    runs-on: (.+)$/gm)].map(m=>m[1]),Array(7).fill("windows-2022"));
 assert.match(audit,/permissions:\n  contents: read\n  actions: read/);
 assert.doesNotMatch(audit,/contents: write|pull-requests: write|publish-windows-release|^  publish:|workflow_dispatch|continue-on-error/m);
 assert.match(jobs.frontend,/--fail-on-warnings/);
 for(const group of ["app","contracts","site"])assert.equal((jobs.frontend.match(new RegExp("ci-evidence\\.mjs test "+group+"\\b","g"))||[]).length,1);
 assert.match(jobs.native,/if: \$\{\{ fromJSON\(needs\.preflight\.outputs\.plan\)\.native == null \}\}/);
 assert.equal((jobs.native.match(/cargo test --locked/g)||[]).length,1);
 assert.match(jobs.native,/instrument-coverage/);assert.match(jobs.native,/llvm-tools-preview/);assert.match(jobs.native,/native-coverage\.lcov/);
 assert.match(jobs.build,/needs: \[preflight, security, frontend, native\]/);
 assert.match(jobs.build,/needs\.frontend\.result == 'success'/);
 assert.match(jobs.build,/needs\.native\.result == 'success'/);
 assert.match(jobs.build,/needs\.security\.result == 'success'/);
 assert.match(jobs.security,/dependency-review\.mjs/);
 assert.doesNotMatch(jobs.security,/cargo test|tauri -- build/);
 assert.match(jobs.build,/\.package == null/);
 assert.match(jobs.build,/\.raw == null/);
 assert.match(jobs.build,/restore raw/);
 assert.equal((audit.match(/compile-windows-portable\.ps1 -Target/g)||[]).length,1);
 assert.doesNotMatch(jobs.package,/compile-windows-portable/);
 assert.equal((audit.match(/toolchain: '1\.100\.1'/g)||[]).length,3);
 for(const workflow of [audit,release]){assert.doesNotMatch(workflow,/node-version: 24\s*$/m);assert.match(workflow,/node-version: '24\.23\.0'/);}
 assert.match(jobs.native,/windowsSchedulerPolicy\.test\.ps1/);assert.match(jobs.native,/windowsPortableProcess\.test\.ps1/);
 assert.match(jobs.build,/stage-raw/);
 assert.match(jobs.package,/needs: \[preflight, security, frontend, native, build\]/);
 assert.match(jobs.package,/needs\.build\.result == 'success'/);
 assert.match(jobs.package,/needs\.frontend\.result == 'success'/);
 assert.match(jobs.package,/needs\.native\.result == 'success'/);
 assert.match(jobs.package,/!\s*fromJSON\(needs\.preflight\.outputs\.plan\)\.packageComplete/);
 assert.match(jobs.package,/check-raw/);assert.match(jobs.package,/-BinaryDirectory/);
 assert.match(jobs.package,/-ExpectedGuiSha256/);assert.match(jobs.package,/-ExpectedCliSha256/);
 assert.match(jobs.package,/restore package/);assert.match(jobs.package,/adopt-package/);
 assert.match(jobs.package,/seal-package/);
 assert.doesNotMatch(jobs.package,/-VerifyCli|verify-cli\.mjs/);
 assert.equal((audit.match(/retention-days: 90/g)||[]).length,2);
 assert.match(jobs.integration,/needs: \[preflight, package\]/);
 assert.ok(jobs.integration.includes("if: ${{ !cancelled() && needs.preflight.result == 'success' && needs.package.result == 'success' }}"),"Integration must run after verified packaging even when upstream evidence jobs are skipped");
 assert.match(jobs.integration,/fail-fast: false/);assert.match(jobs.integration,/suite: \[portable, cli, ghost, reclaim\]/);
 assert.match(jobs.integration,/contains\(fromJSON\(needs\.preflight\.outputs\.plan\)\.suites, matrix\.suite\)/);
 for(const pattern of [/tests\/portable-windows\.ps1 -ExtractorPath/,/tests\/external-cli-windows\.ps1 -CliPath/,/tests\/ghost-zip-integration\.ps1 -ExtractorPath/,/tests\/portable-windows\.ps1 -ReclaimOnly/])assert.match(jobs.integration,pattern);
 assert.equal((jobs.integration.match(/check-package/g)||[]).length,2);
 for(const name of ["preflight","build","package","integration"])assert.doesNotMatch(jobs[name],/always\(\)|success\(\)\s*\|\|/);
 assert.doesNotMatch(audit,/^      (RAW_DIR|PACKAGE_DIR|REUSED_RAW_DIR): .*runner\.temp/m);
});
test("publisher consumes prior proven bytes only, including after merge on master",()=>{
 assert.deepEqual(Object.keys(publisher),["preflight","publish"]);
 assert.deepEqual([...release.matchAll(/^    runs-on: (.+)$/gm)].map(m=>m[1]),Array(2).fill("windows-2022"));
 assert.match(release,/paths: \[\.github\/release-request\.json\]/);
 assert.doesNotMatch(release,/audit-ci-request\.json/);
 assert.match(release,/workflow_dispatch:/);
 assert.match(publisher.preflight,/github\.ref == 'refs\/heads\/master'/);
 assert.match(publisher.preflight,/\$request\.schema -ne 4/);
 assert.match(publisher.preflight,/\$request\.sourceSha -cne \$parent -or \$parent -cne \$env:REQUEST_PARENT/);
 assert.match(publisher.preflight,/require-published-proof/);
 assert.match(publisher.publish,/needs: preflight/);
 assert.match(publisher.publish,/restore package/);assert.match(publisher.publish,/adopt-package/);
 assert.match(publisher.publish,/VERIFIED_ZIP_SHA256:/);assert.match(publisher.publish,/VERIFIED_CHECKSUMS_SHA256:/);
 assert.match(publisher.publish,/publish-windows-release\.mjs/);
 assert.doesNotMatch(release,/cargo test|npm\.cmd (?:ci|test\b|run test:coverage)|package-windows-portable|tauri -- build|continue-on-error|always\(\)/);
 assert.equal((release.match(/contents: write/g)||[]).length,1);
 assert.doesNotMatch(release,/^      PACKAGE_DIR: .*runner\.temp/m);
 const script=read("scripts/publish-windows-release.mjs");
 assert.match(script,/publicationReady\(plan\)/);assert.match(script,/fingerprint\(entries,stage\)/);assert.match(script,/"contracts","security",\.\.\.suites/);
 assert.match(script,/masterMode\?await verifyMaster\(\):await mergeVerified/);
 assert.doesNotMatch(script,/process\.env\.VERIFIED_TREE/);
 assert.match(script,/draft:true, prerelease:false/);
 assert.match(script,/draft:false, prerelease:false, make_latest:"true"/);
 assert.match(script,/assert\.equal\(readback\.prerelease,false\)/);
 assert.match(script,/releases\/latest/);
});
test("exact Windows portable package remains the sole deliverable and CLI runs once",()=>{
 const pack=read("scripts/package-windows-portable.ps1");
 assert.match(pack,/Updainium_\$\(\$arch\)_portable\.zip/);
 assert.match(read("scripts/release-artifacts.mjs"),/return "Updainium_x64_portable\.zip"/);
 assert.match(read("scripts/publish-windows-release.mjs"),/const zip = "Updainium_x64_portable\.zip"/);
 assert.match(jobs.integration,/Updainium_x64_portable\.zip/);
 assert.ok(pack.indexOf("Incorrect portable repository identity.")<pack.indexOf("if ($VerifyCli)"));
 assert.match(pack,/Portable archive content does not match the freshly built file/);
 const cli=read("tests/external-cli-windows.ps1");
 assert.match(cli,/Extracted package did not resolve its own empty catalog/);
 assert.match(cli,/Read-only extracted package query created app-data/);
 assert.match(cli,/\$cli --licenses/);assert.match(cli,/UPDAINIUM-RELEASE-NOTICES-V1/);
 assert.match(cli,/Live manager denial did not identify the read-only override/);
 assert.equal((audit.match(/tests\/external-cli-windows\.ps1 -CliPath/g)||[]).length,1);
});
test("no retired or parallel application workflows remain in the active directory",()=>{
 assert.deepEqual(readdirSync(new URL("../.github/workflows/",import.meta.url)).sort(),["audit-candidate.yml","pages.yml","release-candidate.yml"]);
});

test("Pages builds only trusted master static output; it never duplicates application CI",()=>{
 const pages=read(".github/workflows/pages.yml");
 assert.match(pages,/branches: \[master\]/);
 assert.match(pages,/workflow_run:\n    workflows: \['Publish existing verified Windows portable'\]/);
 assert.match(pages,/github\.event\.workflow_run\.head_repository\.full_name == github\.repository/);
 assert.match(pages,/publishedIdentity\(undefined,\{master:true\}\)/);
 assert.match(pages,/mode.*gh api repos\/lgg\/Updainium\/pages --jq \.build_type/);
 assert.match(pages,/deploy:\n    needs: build/);
 assert.match(pages,/retire_pages:\n    needs: \[build, deploy\]/);
 assert.doesNotMatch(pages,/cargo test|npm (?:ci|test)|package-windows-portable|tauri build|enablement: true/);
 for(const line of pages.split("\n").filter(l=>l.includes("uses:")))assert.match(line,/@[a-f0-9]{40}$/);
});
test("branch retirement rejects moved, unmerged, or PR-owned refs",async()=>{
 const {retireRef}=await import("../.github/scripts/retire-merged.mjs");
 const branch="release/v2.0.2",expected="a".repeat(40),master="b".repeat(40);
 const run=async({first=expected,last=expected,ahead=0,pr=[]}={})=>{
  let reads=0,deletes=0;
  const api=async(path,options={})=>{
   if(options.method==="DELETE"){deletes++;return null;}
   if(path.includes("/git/ref/heads/")){const value=reads++?last:first;return value===null?null:{object:{sha:value}};}
   if(path.includes("/compare/"))return {ahead_by:ahead,base_commit:{sha:master},merge_base_commit:{sha:ahead?"c".repeat(40):expected}};
   if(path.includes("/pulls?"))return pr;
   throw Error("unexpected API "+path);
  };
  return {result:await retireRef(api,branch,expected,master),deletes};
 };
 assert.deepEqual(await run(),{result:"deleted",deletes:1});
 assert.deepEqual(await run({first:null}),{result:"absent",deletes:0});
 assert.deepEqual(await run({first:master}),{result:"moved",deletes:0});
 assert.deepEqual(await run({last:master}),{result:"moved",deletes:0});
 assert.deepEqual(await run({ahead:1}),{result:"not-ancestor",deletes:0});
 assert.deepEqual(await run({pr:[{}]}),{result:"open-pr",deletes:0});
 await assert.rejects(retireRef(async()=>null,"master",expected,master));
});

test("missing packaged license fallback is pinned to each exact reviewed dependency and byte source",async()=>{
 const {reviewedNoticesFor}=await import("../scripts/distribution-notices.mjs");
 const data=JSON.parse(read("scripts/distribution-notices-data.json"));
 const lock=JSON.parse(read("package-lock.json"));
 assert.equal(Object.keys(data.packages).length,13);
 for(const [key,row] of Object.entries(data.packages)){
  const colon=key.indexOf(":"),at=key.lastIndexOf("@");
  const kind=key.slice(0,colon),name=key.slice(colon+1,at),version=key.slice(at+1);
  const review=reviewedNoticesFor(kind,name,version,row.license,row.identity,data);
  assert.ok(review?.files.length,key);
  for(const file of review.files){assert.ok(file.bytes.length);assert.match(file.label,/Git blob [a-f0-9]{40}$/);}
  assert.equal(reviewedNoticesFor(kind,name,version+"-other",row.license,row.identity,data),null);
  assert.equal(reviewedNoticesFor(kind,name,version,"unreviewed",row.identity,data),null);
  const changed={...row.identity};changed[Object.keys(changed)[0]]="wrong";
  assert.equal(reviewedNoticesFor(kind,name,version,row.license,changed,data),null);
  assert.equal(reviewedNoticesFor(kind,name,version,row.license,{...row.identity,dirty:true},data),null);
  const tampered=structuredClone(data);tampered.texts[row.sources[0].blob]=Buffer.from("not the reviewed bytes").toString("base64");
  assert.throws(()=>reviewedNoticesFor(kind,name,version,row.license,row.identity,tampered),/blob changed/);
  if(kind==="npm"){
   const entry=lock.packages["node_modules/"+name];assert.equal(entry.version,version);assert.equal(entry.integrity,row.identity.integrity);assert.equal(entry.license,row.license);
  }else{
   assert.match(row.identity.revision,/^[a-f0-9]{40}$/);
   assert.equal(row.identity.source,"registry+https://github.com/rust-lang/crates.io-index");
  }
 }
 assert.equal(reviewedNoticesFor("npm","unknown","1.0.0","MIT",{integrity:"anything"},data),null);
});
test("reviewed distribution notice inputs do not invalidate application or native test evidence",async()=>{
 const {inputIncludes,fingerprint}=await import("../scripts/ci-evidence.mjs");
 const base=[{path:"package.json",type:"blob",mode:"100644",sha:"a".repeat(40)}];
 for(const path of ["scripts/distribution-notices.mjs","scripts/distribution-notices-data.json"]){
  const next=[...base,{path,type:"blob",mode:"100644",sha:"b".repeat(40)}];
  for(const stage of ["app","native","security","site"]){
   assert.equal(inputIncludes(stage,path),false);assert.equal(fingerprint(base,stage),fingerprint(next,stage));
  }
  for(const stage of ["contracts","build","package","portable","cli","ghost","reclaim"]){
   assert.equal(inputIncludes(stage,path),true);assert.notEqual(fingerprint(base,stage),fingerprint(next,stage));
  }
 }
});
