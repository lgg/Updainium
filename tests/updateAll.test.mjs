import test from "node:test";
import assert from "node:assert/strict";
import {createUpdateAllManager} from "../src/lib/updateAll.ts";
const source={id:"app",repo:"github.com/owner/app",url:"https://github.com/owner/app",version:"2.0.0",assetUrl:"https://example.com/app.zip",assetName:"app.zip",sha256:"a".repeat(64),verificationStatus:"verified",releaseCheckSucceeded:true};
const options={installedVersions:{app:"1.0.0"}};
test("major batch updates require explicit confirmation",async()=>{
  for(const confirmMajor of [undefined,()=>undefined,()=>false,()=>{throw Error("no");}]){
    const manager=createUpdateAllManager({confirmMajor,invoke:async()=>assert.fail("No download"),openPath:async()=>assert.fail("No installation")});
    const result=await manager.run([source],options);
    assert.equal(result.eligible,1);
    assert.equal(result.skipped,1);
    assert.equal(result.completed,0);
  }
});
test("batch rejects concurrent execution and resets after completion",async()=>{
  let confirm;
  const manager=createUpdateAllManager({confirmMajor:()=>new Promise(resolve=>{confirm=resolve;}),invoke:async()=>assert.fail(),openPath:async()=>assert.fail()});
  const first=manager.run([source],options);
  await assert.rejects(manager.run([source],options),/already running/);
  confirm(false);
  assert.equal((await first).skipped,1);
  assert.equal((await manager.run([],options)).total,0);
});

test("bulk progress uses a consistent total and skips a changed source before downloading",async()=>{
  const progress=[];
  const manager=createUpdateAllManager({confirmMajor:()=>true,stillEligible:()=>false,onProgress:p=>progress.push(p),invoke:async()=>assert.fail("stale download"),openPath:async()=>assert.fail("stale install")});
  const result=await manager.run([source,{...source,id:"ineligible",assetUrl:""}],options);
  assert.equal(result.total,2);assert.equal(result.skipped,2);assert.equal(result.completed,0);
  assert.ok(progress.every(p=>p.total===2));
  assert.equal(progress.at(-1).skipped,2);
});

test("successful batch emits only batch progress and verifies artifact",async()=>{
  const progress=[],verified=[];
  const manager=createUpdateAllManager({confirmMajor:()=>true,onProgress:p=>progress.push(p),verifyArtifact:async(s,path,digest)=>verified.push([s.id,path,digest]),invoke:async()=>({path:"/tmp/app.zip",sha256:source.sha256,verified:true}),openPath:async()=>{}});
  const result=await manager.run([source],options);
  assert.equal(result.completed,1);
  assert.deepEqual(verified,[["app","/tmp/app.zip",source.sha256]]);
  assert.ok(progress.every(p=>p.total===1&&typeof p.completed==="number"&&typeof p.failed==="number"));
});
