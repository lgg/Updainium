import test from "node:test";
import assert from "node:assert/strict";
import {createUpdateAllManager,isEligibleForUpdateAll,isVerifiedSource} from "../src/lib/updateAll.ts";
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

test("major comparisons preserve decimal precision above Number.MAX_SAFE_INTEGER",async()=>{
 const item={...source,version:"9007199254740993.0"};
 const manager=createUpdateAllManager({invoke:async()=>assert.fail("major increase requires review"),openPath:async()=>assert.fail()});
 const result=await manager.run([item],{installedVersions:{app:"9007199254740992.0"}});
 assert.equal(result.eligible,1);assert.equal(result.skipped,1);
});
test("duplicate source identities are rejected before operations",async()=>{
 const manager=createUpdateAllManager({invoke:async()=>assert.fail(),openPath:async()=>assert.fail()});
 await assert.rejects(manager.run([source,source],options),/Duplicate/);
});
test("cancelling the remaining batch does not hide an uncertain native result",async()=>{
 let manager;
 const item={...source,portableDirectory:"C:/App"};
 manager=createUpdateAllManager({confirmMajor:()=>true,invoke:async command=>{
  if(command==="download_release_asset_resilient")return {path:"/tmp/app.zip",sha256:source.sha256,verified:true};
  if(command==="portable_install"){manager.cancel();return {version:"1",executable:"app.exe"};}
  assert.fail(command);
 },openPath:async()=>assert.fail()});
 const result=await manager.run([item,{...item,id:"next"}],{installedVersions:{app:"1",next:"1"}});
 assert.equal(result.failed,1);assert.equal(result.cancelled,1);assert.equal(result.results[0].reconciliationRequired,true);
});

test("queue pause and skip affect pending items without interrupting an active transaction",async()=>{
 let manager;const progress=[];
 manager=createUpdateAllManager({confirmMajor:()=>true,onProgress:p=>{
   progress.push(p);
   if(p.currentId==="app"&&!p.paused){manager.pause();assert.equal(manager.skipPending("app"),false);assert.equal(manager.skipPending("next"),true);}
   if(p.paused&&p.skipped===1)manager.resume();
 },invoke:async()=>({path:"/tmp/app.zip",sha256:source.sha256,verified:true}),openPath:async()=>{}});
 const result=await manager.run([source,{...source,id:"next"}],{installedVersions:{app:"1",next:"1"}});
 assert.equal(result.completed,1);assert.equal(result.skipped,1);
 assert.ok(progress.some(p=>p.paused&&p.skipRequested.includes("next")));
});

test("batch review captures installed version before a later confirmation changes observation",async()=>{
 const versions={app:"1.0.0"};
 const manager=createUpdateAllManager({confirmMajor:()=>{versions.app="1.5.0";return true;},stillEligible:(_source,reviewed)=>reviewed===versions.app,invoke:async()=>assert.fail("changed observation"),openPath:async()=>assert.fail()});
 const result=await manager.run([source],{installedVersions:versions});assert.equal(result.skipped,1);assert.equal(result.completed,0);
});

test("queue checks a per-run abort signal and returns every reviewed item",async()=>{
 const signal={aborted:false};
 const manager=createUpdateAllManager({confirmMajor:()=>{signal.aborted=true;return true;},invoke:async()=>assert.fail("aborted"),openPath:async()=>assert.fail()});
 const result=await manager.run([source,{...source,id:"ineligible",assetUrl:""}],{installedVersions:{app:"1",ineligible:"1"},signal});
 assert.equal(result.cancelled,1);assert.equal(result.skipped,1);assert.equal(result.results.length,2);
 assert.deepEqual(result.results.map(item=>item.source.id),["app","ineligible"]);
});
test("queue review cannot mutate the original source after confirmation",async()=>{
 const mutable={...source};
 const manager=createUpdateAllManager({confirmMajor:()=>{mutable.assetUrl="https://other.example/app.zip";return true;},stillEligible:reviewed=>reviewed.assetUrl===mutable.assetUrl,invoke:async()=>assert.fail("stale asset"),openPath:async()=>assert.fail()});
 const result=await manager.run([mutable],options);assert.equal(result.skipped,1);assert.equal(result.results[0].source.assetUrl,source.assetUrl);
});

test("synchronous cancellation from the first active progress prevents transfer",async()=>{
 let manager;let requested=false;
 manager=createUpdateAllManager({confirmMajor:()=>true,onProgress:p=>{if(p.currentId&&!requested){requested=true;manager.cancel();}},invoke:async()=>assert.fail("cancelled transfer"),openPath:async()=>assert.fail("cancelled installer")});
 const result=await manager.run([source],options);
 assert.equal(result.cancelled,1);assert.equal(result.completed,0);assert.equal(result.failed,0);
});
test("abort during transfer prevents subsequent mutation even without a native cancel request",async()=>{
 const signal={aborted:false};
 const manager=createUpdateAllManager({confirmMajor:()=>true,invoke:async command=>{assert.equal(command,"download_release_asset_resilient");signal.aborted=true;return {path:"/tmp/app.zip",sha256:source.sha256,verified:true};},openPath:async()=>assert.fail("aborted installer")});
 const result=await manager.run([source],{...options,signal});
 assert.equal(result.cancelled,1);assert.equal(result.failed,0);
});

test("reviewed batch baseline is revalidated after transfer and before installer mutation",async()=>{
 let current="1.0.0",transferred=0;
 const manager=createUpdateAllManager({confirmMajor:()=>true,stillEligible:(_source,reviewed)=>reviewed===current,invoke:async command=>{
   assert.equal(command,"download_release_asset_resilient");transferred++;current="1.1.0";return {path:"/tmp/app.zip",sha256:source.sha256,verified:true};
 },openPath:async()=>assert.fail("review changed during transfer")});
 const result=await manager.run([source],{installedVersions:{app:"1.0.0"}});
 assert.equal(transferred,1);assert.equal(result.completed,0);assert.equal(result.failed,1);
});

test("batch progress observer failures and mutable snapshots do not change results or confirmation",async()=>{
 const events=[],urls=[];
 const manager=createUpdateAllManager({confirmMajor:items=>{items[0].source.assetUrl="https://other.invalid/app";items[0].id="other";return true;},stillEligible:reviewed=>{reviewed.assetUrl="https://other.invalid/app";return true;},onProgress:p=>{p.statuses.app="cancelled";p.skipRequested.push("app");throw Error("render failed");},onUpdateProgress:p=>events.push(p),invoke:async(_command,args)=>{urls.push(args.url);return {path:"/tmp/app.zip",sha256:source.sha256,verified:true};},openPath:async()=>{}});
 const result=await manager.run([source],options);
 assert.equal(result.completed,1);assert.deepEqual(urls,[source.assetUrl]);
 assert.equal(result.results[0].source.id,"app");assert.equal(events.at(-1).statuses.app,"completed");assert.deepEqual(events.at(-1).skipRequested,[]);
});
test("a failing eligibility observer skips only that item and keeps completed results",async()=>{
 const manager=createUpdateAllManager({confirmMajor:()=>true,stillEligible:s=>{if(s.id==="next")throw Error("stale");return true;},invoke:async()=>({path:"/tmp/app.zip",sha256:source.sha256,verified:true}),openPath:async()=>{}});
 const result=await manager.run([source,{...source,id:"next"}],{installedVersions:{app:"1",next:"1"}});
 assert.equal(result.completed,1);assert.equal(result.skipped,1);assert.equal(result.results.length,2);
});

test("skip requested by the final eligibility observer prevents any transfer",async()=>{
 let manager;let requested=false;
 manager=createUpdateAllManager({confirmMajor:()=>true,stillEligible:()=>{
   if(!requested){requested=true;assert.equal(manager.skipPending("app"),true);}
   return true;
 },invoke:async()=>assert.fail("skipped application downloaded"),openPath:async()=>assert.fail("skipped application installed")});
 const result=await manager.run([source],options);
 assert.equal(result.skipped,1);assert.equal(result.completed,0);assert.equal(result.failed,0);
});
test("terminal progress cannot retain a pause when all pending items have been skipped",async()=>{
 let manager;let last,requested=false;
 manager=createUpdateAllManager({confirmMajor:()=>true,onProgress:p=>{
   last=p;
   if(p.currentId===null&&!requested&&p.statuses?.app==="pending"){requested=true;assert.equal(manager.pause(),true);assert.equal(manager.skipPending("app"),true);}
 },invoke:async()=>assert.fail("skipped application downloaded"),openPath:async()=>assert.fail("skipped application installed")});
 const result=await manager.run([source],options);
 assert.equal(result.skipped,1);assert.equal(last.paused,false);assert.equal(last.statuses.app,"skipped");
});

test("contradictory integrity evidence and malformed release success cannot authorize batch update",()=>{
 for(const patch of [{hashVerified:false,sha256:undefined},{hashVerified:true,verificationStatus:"failed"},{hashVerified:true,verificationStatus:"pending"},{releaseCheckSucceeded:"true"},{releaseCheckSucceeded:null}]){
  assert.equal(isEligibleForUpdateAll({...source,...patch},options.installedVersions),false);
 }
 assert.equal(isVerifiedSource({hashVerified:true,verificationStatus:"pending"}),false);
 assert.equal(isEligibleForUpdateAll(source,options.installedVersions),true);
});

test("batch publishes per-file progress separately from queue counters, rejecting stale native IDs",async()=>{
 let manager;const transfer=[],queue=[];
 manager=createUpdateAllManager({confirmMajor:()=>true,onProgress:p=>queue.push(p),onTransferProgress:p=>transfer.push(p),invoke:async(command,args)=>{
   assert.equal(command,"download_release_asset_resilient");
   assert.equal(manager.downloadManager.acceptNativeProgress({downloadId:"old-attempt",phase:"downloading",received:50,total:100}),undefined);
   assert.equal(manager.downloadManager.acceptNativeProgress({downloadId:args.downloadId,phase:"downloading",received:50,total:100}),"app");
   return {path:"/tmp/app.zip",sha256:source.sha256,verified:true};
 },openPath:async()=>{}});
 const result=await manager.run([source],options);
 assert.equal(result.completed,1);
 assert.ok(transfer.some(p=>p.downloadId==="app"&&p.received===50&&p.total===100));
 assert.ok(transfer.every(p=>p.downloadId==="app"));
 assert.ok(queue.every(p=>typeof p.completed==="number"&&typeof p.total==="number"));
});
