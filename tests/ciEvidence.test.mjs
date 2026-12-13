import test from "node:test";
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {fingerprint,inputIncludes,testGroup,makePlan,publicationReady,eligibleRun,artifactFor,verifyArchive,sameRecipe,latestJobs,workflowPath,legacyWorkflow,suites} from "../scripts/ci-evidence.mjs";
const blob=(path,c="a")=>({path,type:"blob",mode:"100644",sha:c.repeat(40)});
const entries=[blob("src/lib/app.ts"),blob("src-tauri/src/lib.rs"),blob("package.json"),blob("package-lock.json"),blob("src-tauri/Cargo.lock"),blob("README.md"),blob("docs/audit.md"),blob("site/index.html"),blob("tests/feature.test.ts"),blob("tests/releaseWorkflow.test.mjs"),blob("tests/site.test.mjs"),blob("tests/portable-windows.ps1"),blob("tests/external-cli-windows.ps1"),blob("tests/ghost-zip-integration.ps1"),blob("scripts/package-windows-portable.ps1"),blob("scripts/compile-windows-portable.ps1"),blob("scripts/release-artifacts.mjs"),blob("scripts/ci-evidence.mjs"),{...blob(workflowPath),sha:legacyWorkflow},blob(".github/audit-ci-request.json")];
const change=(rows,path)=>rows.map(e=>e.path===path?{...e,sha:"b".repeat(40)}:e);
const step=name=>({name,conclusion:"success"});
const job=(name,...steps)=>({name,conclusion:"success",run_attempt:1,completed_at:"2026-01-01T00:01:00Z",started_at:name.startsWith("Integration (")?"2026-01-01T00:02:00Z":"2026-01-01T00:00:00Z",steps:steps.map(step)});
const run={id:123,workflow_id:451685459,path:workflowPath,event:"push",status:"completed",actor:{login:"lgg"},triggering_actor:{login:"lgg"},head_repository:{full_name:"lgg/Updainium"},head_branch:"release/v2.0.2",head_sha:"e".repeat(40),run_attempt:1};
const jobs=[job("Verify exact authorized audit candidate"),job("Frontend typecheck and tests","Typecheck frontend","Run JavaScript tests once with coverage"),job("Native Windows tests and safety probes","Execute native tests once with coverage"),job("Compile once and retain exact binaries","Compile Windows x64 only","Preserve compiled binaries before packaging"),job("Package and retain verified portable ZIP","Package verified binaries without compilation","Preserve ZIP before integration tests"),...suites.map(s=>job("Integration ("+s+")","Verify and test exact downloadable ZIP")),{...job("Locked dependency advisory and license evidence","Review complete locked dependency graph","Retain dependency evidence"),completed_at:new Date().toISOString()}];
const artifacts=[{id:11,name:"updainium-windows-binaries-1",expired:false,size_in_bytes:100,digest:"sha256:"+"a".repeat(64),workflow_run:{id:123,head_sha:run.head_sha}},{id:12,name:"updainium-windows-release-1",expired:false,size_in_bytes:100,digest:"sha256:"+"b".repeat(64),workflow_run:{id:123,head_sha:run.head_sha}}];
const history=[{run,entries,jobs,artifacts}];
test("commit, branch and inert authorization metadata are not computation inputs",()=>{
 for(const stage of ["app","native","build","package","contracts","site",...suites])assert.equal(fingerprint(entries,stage),fingerprint(change(entries,".github/audit-ci-request.json"),stage));
 const p=makePlan(change(entries,"README.md"),history);
 assert.ok(publicationReady(p));assert.equal(p.package.id,12);assert.equal(p.site,null);
 assert.equal(p.app,123);assert.equal(p.native,123);assert.deepEqual(p.suites,suites);
});
test("CI-only test fix never rebuilds or repeats application or Rust tests",()=>{
 const p=makePlan(change(entries,"tests/releaseWorkflow.test.mjs"),history);
 assert.equal(p.contracts,null);assert.equal(p.app,123);assert.equal(p.native,123);
 assert.equal(p.package.id,12);assert.deepEqual(p.suites,suites);assert.ok(!publicationReady(p));
 const current=change(entries,"tests/releaseWorkflow.test.mjs");
 const verified=makePlan(current,[{...history[0],entries:current}]);
 assert.equal(verified.contracts,123);assert.equal(verified.package.id,12);assert.ok(publicationReady(verified));
 const failed=jobs.map(j=>j.name==="Frontend typecheck and tests"?{...j,conclusion:"failure",steps:[step("Typecheck frontend"),step("Run application JavaScript tests"),{name:"Run release contract tests",conclusion:"failure"}]}:j);
 const rejected=makePlan(current,[{...history[0],entries:current,jobs:failed},...history]);
 assert.equal(rejected.contracts,null);assert.equal(rejected.app,123);assert.equal(rejected.native,123);assert.equal(rejected.package.id,12);assert.ok(!publicationReady(rejected));
});
test("real source/dependency change invalidates affected proof",()=>{
 for(const path of ["src/lib/app.ts","src-tauri/src/lib.rs","package-lock.json","src-tauri/Cargo.lock"]){
  const p=makePlan(change(entries,path),history);
  assert.equal(p.app,null);assert.equal(p.native,path==="src/lib/app.ts"?123:null);assert.equal(p.raw,null);assert.equal(p.package,null);assert.ok(!publicationReady(p));
 }
});
test("test-only and integration-only changes are independently scoped",()=>{
 const p=makePlan(change(entries,"tests/feature.test.ts"),history);
 assert.equal(p.app,null);assert.equal(p.native,123);assert.equal(p.package.id,12);
 const q=makePlan(change(entries,"tests/external-cli-windows.ps1"),history);
 assert.equal(q.package.id,12);assert.deepEqual(q.suites,["portable","ghost","reclaim"]);assert.ok(!publicationReady(q));
});
test("partial failure preserves passed stages but never promotes a failed suite",()=>{
 const failed=jobs.map(j=>j.name==="Integration (cli)"?{...j,conclusion:"failure"}:j);
 const p=makePlan(entries,[{...history[0],jobs:failed}]);
 assert.equal(p.package.id,12);assert.deepEqual(p.suites,["portable","ghost","reclaim"]);assert.ok(!publicationReady(p));
 const expired=makePlan(entries,[{...history[0],artifacts:artifacts.map(a=>a.id===12?{...a,expired:true}:a)}]);
 assert.equal(expired.package,null);assert.equal(expired.raw.id,11);assert.ok(!publicationReady(expired));
});
test("foreign, untrusted, incomplete or ambiguous evidence cannot be reused",()=>{
 for(const bad of [{...run,event:"pull_request"},{...run,head_repository:{full_name:"fork/Updainium"}},{...run,workflow_id:1},{...run,status:"in_progress"}]){
  assert.equal(eligibleRun(bad),false);assert.equal(makePlan(entries,[{...history[0],run:bad}]).package,null);
 }
 assert.equal(makePlan(entries,[{...history[0],entries:change(entries,workflowPath)}]).package,null);
 assert.equal(makePlan(entries,[{...history[0],jobs:jobs.slice(1)}]).package,null);
 assert.equal(artifactFor(run,jobs[4],[...artifacts,artifacts[1]],"package"),null);
 assert.equal(artifactFor(run,jobs[4],artifacts.map(a=>({...a,digest:""})),"package"),null);
});
test("only exact original artifact bytes pass the archive proof",()=>{
 const bytes=Buffer.from("original bytes"),proof={size:bytes.length,digest:"sha256:"+createHash("sha256").update(bytes).digest("hex")};
 verifyArchive(bytes,proof);assert.throws(()=>verifyArchive(Buffer.from("modified bytes"),proof));assert.throws(()=>verifyArchive(bytes,{...proof,size:0}));
});
test("unknown runtime files are included; groups never drop standalone tests",()=>{
 assert.ok(inputIncludes("build","new-runtime/config.json"));
 assert.equal(testGroup("tests/new.test.ts"),"app");assert.equal(testGroup("tests/releaseWorkflow.test.mjs"),"contracts");assert.equal(testGroup("tests/site.test.mjs"),"site");
 assert.equal(testGroup("tests/portable-windows.ps1"),undefined);
 assert.ok(inputIncludes("build","static/logo.png"));assert.ok(inputIncludes("build","src-tauri/tauri.conf.json"));
 assert.notEqual(fingerprint(entries,"build"),fingerprint([...entries,blob("new-runtime/config.json")],"build"));
});

test("unrelated workflow edits do not invalidate unchanged job recipes",()=>{
 const a="env:\n  RELEASE_CHANNEL: stable\njobs:\n  preflight:\n    steps:\n      - run: verify\n  frontend:\n    steps:\n      - run: tests\n  native:\n    steps:\n      - run: cargo test\n";
 const b=a.replace("- run: tests","- run: revised tests");
 assert.equal(sameRecipe(a,b,"native"),true);assert.equal(sameRecipe(a,b,"frontend"),false);
 assert.equal(sameRecipe(a,b.replace("stable","beta"),"native"),false);
});
test("failed-job retries retain latest actual results from independent attempts",()=>{
 const rows=[{id:1,name:"frontend",run_attempt:1,conclusion:"success"},{id:2,name:"native",run_attempt:1,conclusion:"failure"},{id:3,name:"native",run_attempt:2,conclusion:"success"}];
 assert.deepEqual(latestJobs(rows).map(j=>j.id),[1,3]);
});
test("frontend UI-only edit does not invalidate native proof, shared data does",()=>{
 assert.equal(fingerprint(entries,"native"),fingerprint(change(entries,"src/lib/app.ts"),"native"));
 const shared=[...entries,blob("src/lib/nativeManagerContract.json")];
 assert.notEqual(fingerprint(shared,"native"),fingerprint(change(shared,"src/lib/nativeManagerContract.json"),"native"));
 assert.ok(inputIncludes("native","tests/fixtures/native-identities.json"));
});

test("integration evidence must belong to the selected package attempt",()=>{
 const early=jobs.map(j=>j.name==="Integration (cli)"?{...j,started_at:"2025-12-31T23:59:00Z"}:j);
 assert.equal(makePlan(entries,[{...history[0],jobs:early}]).suites.includes("cli"),false);
 assert.equal(eligibleRun({...run,actor:{login:"other"}}),false);
});
test("a later contract failure cannot erase successful application steps",()=>{
 const failed=jobs.map(j=>j.name==="Frontend typecheck and tests"?{...j,conclusion:"failure"}:j);
 assert.equal(makePlan(entries,[{...history[0],jobs:failed}]).app,123);
});

test("package-only changes reuse compiled raw binaries but require fresh exact ZIP evidence",()=>{
 const path="scripts/package-windows-portable.ps1",next=change(entries,path);
 assert.equal(fingerprint(entries,"build"),fingerprint(next,"build"));
 assert.notEqual(fingerprint(entries,"package"),fingerprint(next,"package"));
 const p=makePlan(next,history);assert.equal(p.raw.id,11);assert.equal(p.package,null);
 const compiler=change(entries,"scripts/compile-windows-portable.ps1");
 assert.notEqual(fingerprint(entries,"build"),fingerprint(compiler,"build"));
 assert.equal(makePlan(compiler,history).raw,null);
});

test("fresh exact dependency evidence is independently required for publication",()=>{
 const stale=jobs.map(j=>j.name==="Locked dependency advisory and license evidence"?{...j,completed_at:"2020-01-01T00:00:00Z"}:j);
 const old=makePlan(entries,[{...history[0],jobs:stale}]);assert.equal(old.security,null);assert.equal(old.raw.id,11);assert.equal(old.package.id,12);assert.ok(!publicationReady(old));
 const missing=makePlan(entries,[{...history[0],jobs:jobs.filter(j=>j.name!=="Locked dependency advisory and license evidence")}]);assert.equal(missing.security,null);assert.ok(!publicationReady(missing));
 const fresh=makePlan(entries,history);assert.equal(fresh.security,123);
 assert.ok(publicationReady(fresh,fresh.securityCheckedAt+24*60*60*1000));
 assert.ok(!publicationReady(fresh,fresh.securityCheckedAt+24*60*60*1000+1));
 assert.ok(!publicationReady({...fresh,securityCheckedAt:null}));
 assert.ok(!publicationReady(fresh,fresh.securityCheckedAt-1));
});
