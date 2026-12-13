import test from "node:test";
import assert from "node:assert/strict";
import {inputDigest,isBuildInput,verificationSteps,selectVerifiedPackage,requiredJobs} from "../scripts/verified-windows-inputs.mjs";
import {requireEquivalent} from "../scripts/promotion-gate.mjs";
const ref="a".repeat(40);
const workflow=["jobs:","  preflight:","    steps: []",...["frontend","native","build","package","integration"].flatMap(n=>["  "+n+":","    runs-on: windows-2022","    steps:","      - run: verify-"+n])].join("\n");
const files=new Map([["src/app.ts","1"],["src-tauri/src/lib.rs","2"],["package-lock.json","3"],["tests/app.test.ts","4"],["README.md","5"]]);
function hash(entries=files,wf=workflow,sha=ref){return inputDigest(sha,(cmd)=>cmd==="show"?wf:[...entries].sort().map(([path,value])=>"100644 blob "+value.repeat(40)+"\t"+path+"\0").join(""));}
test("metadata, authorization and branch/commit identity do not invalidate application evidence",()=>{
 const same=new Map(files);same.set("README.md","6");same.set("docs/audit.md","7");same.set(".github/release-request.json","8");same.set("scripts/publish-windows-release.mjs","9");
 assert.equal(hash(same,workflow.replace("    steps: []","    steps: [reuse]"),"b".repeat(40)),hash());
 const w=workflow.replace("    runs-on: windows-2022","    if: needs.preflight.outputs.reuse != 'true'\n    runs-on: windows-2022");
 assert.equal(hash(files,w),hash());
 requireEquivalent("b".repeat(40),hash(),()=>hash(same));
});
test("real source, locked dependencies, tests and build commands invalidate evidence",()=>{
 for(const path of ["src/app.ts","src-tauri/src/lib.rs","package-lock.json","tests/app.test.ts"]){const changed=new Map(files);changed.set(path,"9");assert.notEqual(hash(changed),hash());}
 assert.notEqual(hash(files,workflow.replace("verify-native","other-native-test")),hash());
 assert.throws(()=>requireEquivalent(ref,hash(),()=>hash(files,workflow.replace("verify-native","different"))));
 assert.equal(isBuildInput("src/lib/embedded.md"),true);assert.equal(isBuildInput("static/readme.md"),true);
 assert.throws(()=>verificationSteps(workflow.replace("  native:","  missing:")));
});

test("select the exact package attempt whose downstream integration passed",()=>{
 const job=(name,attempt,start,end,conclusion="success")=>({name,run_attempt:attempt,started_at:start,completed_at:end,conclusion});
 const jobs=requiredJobs.slice(0,4).map(n=>job(n,1,"2026-01-01T00:00:00Z","2026-01-01T00:01:00Z"));
 jobs.push(job(requiredJobs[4],1,"2026-01-01T00:02:00Z","2026-01-01T00:03:00Z"));
 for(const n of requiredJobs.slice(5))jobs.push(job(n,1,"2026-01-01T00:04:00Z","2026-01-01T00:05:00Z"));
 const artifacts=[{name:"updainium-windows-release-1",workflow_run:{head_sha:ref},expired:false}];
 assert.equal(selectVerifiedPackage(jobs,artifacts,ref),artifacts[0]);
 jobs.push(job(requiredJobs[4],2,"2026-01-01T00:06:00Z","2026-01-01T00:07:00Z"));
 artifacts.push({name:"updainium-windows-release-2",workflow_run:{head_sha:ref},expired:false});
 assert.equal(selectVerifiedPackage(jobs,artifacts,ref),artifacts[0]);
 for(const n of requiredJobs.slice(5))jobs.push(job(n,3,"2026-01-01T00:08:00Z","2026-01-01T00:09:00Z"));
 assert.equal(selectVerifiedPackage(jobs,artifacts,ref),artifacts[1]);
 artifacts[1].expired=true;assert.equal(selectVerifiedPackage(jobs,artifacts,ref),artifacts[0]);
 artifacts[0].expired=true;assert.equal(selectVerifiedPackage(jobs,artifacts,ref),null);
 assert.notEqual(hash(files,workflow.replace("    runs-on: windows-2022","    if: false\n    runs-on: windows-2022")),hash());
});
