import test from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
const read=path=>readFileSync(new URL("../"+path,import.meta.url),"utf8");
test("release manifests and locks are synchronized and release request is isolated",()=>{
 const pkg=JSON.parse(read("package.json")),lock=JSON.parse(read("package-lock.json")),tauri=JSON.parse(read("src-tauri/tauri.conf.json"));
 assert.equal(pkg.version,"2.0.1");assert.equal(lock.version,pkg.version);assert.equal(lock.packages[""].version,pkg.version);assert.equal(tauri.version,pkg.version);
 for(const path of ["src-tauri/Cargo.toml","src-tauri/Cargo.lock"])assert.equal(read(path).match(/(?:^|\n)name = "updainium"\nversion = "([^"]+)"/)?.[1],pkg.version);
 const workflow=read(".github/workflows/release-candidate.yml");
 assert.match(workflow,/paths: \[\.github\/release-request\.json\]/);
 assert.match(workflow,/\$request\.schema -ne 3/);
 assert.equal((workflow.match(/^  verify:/gm)??[]).length,1);assert.equal((workflow.match(/^  publish:/gm)??[]).length,1);
 assert.equal((workflow.match(/runs-on: \[self-hosted, Windows, X64, updainium-runner-win-ci\]/g)??[]).length,2);
 assert.doesNotMatch(workflow,/v?2\.0\.0|workflow_dispatch|ubuntu-latest|windows-latest|macos-latest/);
 assert.match(workflow,/needs: verify/);assert.match(workflow,/VERIFIED_TREE: /);assert.match(workflow,/VERIFIED_ZIP_SHA256: /);assert.match(workflow,/VERIFIED_CHECKSUMS_SHA256: /);
 assert.equal((workflow.match(/scripts\/package-windows-portable\.ps1/g)??[]).length,1);
 assert.match(workflow,/tests\/ghost-zip-integration\.ps1/);assert.match(workflow,/--fail-on-warnings/);
 assert.match(workflow,/name: \$\{\{ needs\.verify\.outputs\.artifact_name \}\}/);
});
