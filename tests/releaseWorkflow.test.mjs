import test from "node:test";
import assert from "node:assert/strict";
import {cargoPackageVersion,stableVersion} from "../scripts/release-gate.mjs";
import {readFileSync} from "node:fs";
const read=path=>readFileSync(new URL("../"+path,import.meta.url),"utf8");
const workflow=read(".github/workflows/release-candidate.yml").replaceAll("\r\n","\n");
const sections=Object.fromEntries([...workflow.matchAll(/^  ([a-z]+):\n([\s\S]*?)(?=^  [a-z]+:\n|(?![\s\S]))/gm)].map(([,name,body])=>[name,body]));
test("release manifests stay synchronized without pinning a specific release",()=>{
 const pkg=JSON.parse(read("package.json")),lock=JSON.parse(read("package-lock.json")),tauri=JSON.parse(read("src-tauri/tauri.conf.json"));
 assert.match(pkg.version,stableVersion);assert.equal(lock.version,pkg.version);assert.equal(lock.packages[""].version,pkg.version);assert.equal(tauri.version,pkg.version);
 for(const path of ["src-tauri/Cargo.toml","src-tauri/Cargo.lock"])assert.equal(cargoPackageVersion(read(path)),pkg.version);
 const windowsFeatures=read("src-tauri/Cargo.toml").split(/\r?\n/).find(line=>line.startsWith("windows-sys = "));
 assert.ok(windowsFeatures);assert.doesNotMatch(windowsFeatures, /","/, "Tauri CLI would rewrite Cargo.toml");
});
test("isolated authorization and independently retryable stages remain mandatory",()=>{
 assert.match(workflow,/paths: \[\.github\/release-request\.json\]/);
 assert.match(workflow,/branches: \['release\/\*\*'\]/);
 assert.match(sections.preflight,/\$request\.schema -ne 4/);
 assert.match(sections.preflight,/REQUEST_PARENT/);
 assert.match(sections.preflight,/--preflight/);
 assert.deepEqual(Object.keys(sections).filter(k=>["preflight","frontend","native","build","package","integration","publish"].includes(k)),["preflight","frontend","native","build","package","integration","publish"]);
 assert.equal((workflow.match(/runs-on: windows-2022/g)??[]).length,7);
 assert.doesNotMatch(workflow,/workflow_dispatch/);
 assert.deepEqual([...workflow.matchAll(/^    runs-on: (.+)$/gm)].map(match=>match[1]),Array(7).fill("windows-2022"));
 assert.equal((workflow.match(/node-version: 24/g)??[]).length,7);
 assert.match(sections.frontend,/needs: preflight/);assert.match(sections.frontend,/--fail-on-warnings/);assert.match(sections.frontend,/npm\.cmd run test:coverage/);
 assert.equal((sections.frontend.match(/npm\.cmd (?:run test:coverage|test\b)/g)||[]).length,1);
 assert.match(sections.native,/needs: preflight/);assert.match(sections.native,/cargo test --locked/);
 assert.equal((sections.native.match(/cargo test --locked/g)||[]).length,1);
 assert.match(sections.native,/instrument-coverage/);
 assert.match(sections.native,/llvm-tools-preview/);
 assert.match(sections.native,/scripts\/native-coverage\.ps1/);
 assert.match(sections.native,/native-coverage\.lcov/);
 assert.match(sections.native,/tests\/portable-windows\.ps1 -TransportOnly/);assert.doesNotMatch(sections.native,/tests\/portable-windows\.ps1 -ReclaimOnly/);
 assert.match(sections.build,/needs: \[preflight, frontend, native\]/);
 assert.match(sections.build,/-BuildOnly/);assert.match(sections.build,/stage-raw/);assert.match(sections.build,/actions\/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02/);
 assert.match(sections.package,/needs: \[preflight, build\]/);assert.match(sections.package,/needs\.build\.outputs\.artifact_name/);
 assert.match(sections.package,/check-raw/);assert.match(sections.package,/-BinaryDirectory/);assert.match(sections.package,/-ExpectedGuiSha256/);assert.match(sections.package,/-ExpectedCliSha256/);
 assert.doesNotMatch(sections.package,/-VerifyCli|verify-cli\.mjs/);
 assert.match(sections.package,/seal-package/);assert.match(sections.package,/actions\/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02/);
 assert.match(sections.integration,/needs: \[preflight, package\]/);assert.match(sections.integration,/fail-fast: false/);assert.match(sections.integration,/suite: \[portable, cli, ghost, reclaim\]/);
 assert.match(sections.integration,/tests\/portable-windows\.ps1 -ExtractorPath/);assert.match(sections.integration,/tests\/external-cli-windows\.ps1 -CliPath/);assert.match(sections.integration,/tests\/ghost-zip-integration\.ps1 -ExtractorPath/);assert.match(sections.integration,/tests\/portable-windows\.ps1 -ReclaimOnly/);
 assert.equal((sections.integration.match(/check-package/g)??[]).length,2);
 assert.match(sections.publish,/needs: \[preflight, package, integration\]/);
 for(const name of ["integration","publish"]){
  const job=sections[name];
  assert.match(job,/needs\.package\.outputs\.artifact_name/);
  assert.match(job,/VERIFIED_TREE: /);assert.match(job,/VERIFIED_ZIP_SHA256: /);assert.match(job,/VERIFIED_CHECKSUMS_SHA256: /);
  assert.doesNotMatch(job,/cargo test|npm\.cmd (?:test\b|run test:coverage)|package-windows-portable|tauri -- build/);
 }
 assert.equal((workflow.match(/-BuildOnly/g)??[]).length,1);
 assert.equal((workflow.match(/retention-days: 14/g)??[]).length,2);
 assert.equal((workflow.match(/contents: write/g)??[]).length,1);
 assert.doesNotMatch(workflow,/^      (RAW_DIR|PACKAGE_DIR): .*runner\.temp/m,"runner context is only available in steps");
 assert.match(sections.publish,/contents: write/);
 assert.doesNotMatch(workflow,/continue-on-error/);
 // Failure diagnostics may be retained, but neither a test/build step nor
 // publication can run under an unconditional success-bypassing guard.
 const diagnosticSteps=[...workflow.matchAll(/^      - name: ([^\n]+)\n        if: always\(\)\n        uses: actions\/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02\n/gm)].map(match=>match[1]);
 assert.deepEqual(diagnosticSteps,["Retain JavaScript coverage evidence","Retain native coverage and test evidence"]);
 assert.equal((workflow.match(/always\(\)/g)||[]).length,diagnosticSteps.length);
 for(const name of ["preflight","build","package","integration","publish"])assert.doesNotMatch(sections[name],/always\(\)|success\(\)\s*\|\|/);
});
test("stable release publisher explicitly clears prerelease and verifies latest",()=>{
 const publisher=read("scripts/publish-windows-release.mjs");
 assert.match(publisher,/draft:true, prerelease:false/);
 assert.match(publisher,/draft:false, prerelease:false, make_latest:"true"/);
 assert.match(publisher,/assert\.equal\(readback\.prerelease,false\)/);
 assert.match(publisher,/releases\/latest/);
 assert.doesNotMatch(publisher,/name:"Updainium 2\.0\.1/);
 const legacy=read(".github/workflows/ci.yml");
 assert.match(legacy,/if: \$\{\{ false \}\} # Retired duplicate Windows build/);
 assert.equal((legacy.match(/^    if: \$\{\{ false \}\}/gm)??[]).length,3);
});

test("package, publisher and integration use the same permanent Windows filename",()=>{
 assert.match(read("scripts/package-windows-portable.ps1"),/Updainium_\$\(\$arch\)_portable\.zip/);
 assert.match(read("scripts/release-artifacts.mjs"),/return "Updainium_x64_portable\.zip"/);
 assert.match(read("scripts/publish-windows-release.mjs"),/const zip = "Updainium_x64_portable\.zip"/);
 assert.match(sections.integration,/Updainium_x64_portable\.zip/);
});


test("both candidate pipelines defer executable smoke tests to the single mandatory CLI integration",()=>{
 const audit=read(".github/workflows/audit-candidate.yml").replaceAll("\r\n","\n");
 for(const body of [workflow,audit]){
  const packageJob=body.split("\n  package:\n")[1].split("\n  integration:\n")[0];
  const integrationJob=body.split("\n  integration:\n")[1];
  assert.match(packageJob,/-BinaryDirectory/);
  assert.doesNotMatch(packageJob,/-VerifyCli|verify-cli\.mjs/);
  assert.match(integrationJob,/suite: \[portable, cli, ghost, reclaim\]/);
  assert.equal((integrationJob.match(/tests\/external-cli-windows\.ps1 -CliPath/g)||[]).length,1);
 }
 const pack=read("scripts/package-windows-portable.ps1");
 assert.ok(pack.indexOf("Incorrect portable repository identity.")<pack.indexOf("if ($VerifyCli)"));
 assert.match(pack,/Portable archive content does not match the freshly built file/);
 const cli=read("tests/external-cli-windows.ps1");
 assert.match(cli,/Extracted package did not resolve its own empty catalog/);
 assert.match(cli,/Read-only extracted package query created app-data/);
 assert.match(cli,/Live manager denial did not identify the read-only override/);
});

test("verification-only release-branch requests remain disjoint from publishing authorization",()=>{
 const audit=read(".github/workflows/audit-candidate.yml").replaceAll("\r\n","\n");
 assert.match(audit,/branches: \[audit\/fix-29, 'release\/v\*'\]/);
 assert.match(audit,/paths: \[\.github\/audit-ci-request\.json\]/);
 assert.match(audit,/\[verify audit candidate\]/);
 assert.match(audit,/\$env:GITHUB_REF -cne \('refs\/heads\/release\/v' \+ \$version\)/);
 assert.match(audit,/\$request\.sourceSha -cne \$parent -or \$parent -cne \$env:REQUEST_PARENT/);
 assert.match(audit,/\$paths\.Count -ne 1 -or \$paths\[0\] -cne '\.github\/audit-ci-request\.json'/);
 assert.deepEqual([...audit.matchAll(/^    runs-on: (.+)$/gm)].map(match=>match[1]),Array(6).fill("windows-2022"));
 assert.match(audit,/permissions:\n  contents: read/);
 assert.doesNotMatch(audit,/contents: write|pull-requests: write|publish-windows-release|^  publish:|workflow_dispatch/m);
 assert.match(workflow,/paths: \[\.github\/release-request\.json\]/);
 assert.doesNotMatch(workflow,/audit-ci-request\.json/);
});
