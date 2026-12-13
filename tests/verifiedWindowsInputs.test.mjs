import test from "node:test";
import assert from "node:assert/strict";
import {inputDigest,isBuildInput,verificationSteps} from "../scripts/verified-windows-inputs.mjs";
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
