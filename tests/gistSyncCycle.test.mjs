import test from "node:test";
import assert from "node:assert/strict";
import {normalizeSyncConfig,syncDue,syncTargetsMain,syncIdentity,syncAfterRestore,syncForSelection} from "../src/lib/gistSyncConfig.ts";
import {syncCycle,syncDecision} from "../src/lib/gistSyncCycle.ts";

test("first sync never overwrites a different remote, conflicts pause both directions",()=>{
  assert.equal(syncDecision("a","b"),"review");
  assert.equal(syncDecision("a","a"),"synced");
  assert.equal(syncDecision("b","a","a"),"upload");
  assert.equal(syncDecision("a","b","a"),"incoming");
  assert.equal(syncDecision("b","c","a"),"conflict");
});
test("local-only opt-in config, due time, restart, pause and failure backoff",()=>{
  assert.equal(normalizeSyncConfig(null),null);
  assert.equal(normalizeSyncConfig({login:"alice",gistId:"../x",interval:"daily"}),null);
  const c=normalizeSyncConfig({login:"Alice",gistId:"abc",interval:"hourly",lastChecked:1000});
  assert.equal(c.login,"alice");
  assert.equal(syncDue(c,3600999),false);
  assert.equal(syncDue(c,3601000),true);
  assert.equal(syncDue({...c,status:"conflict"},1e10),false);
  assert.equal(syncDue({...c,failures:10},3601000),false);
  assert.equal(syncDue(c,500),true);
});
test("automatic sync is tied to the selected main backup", async()=>{const config=normalizeSyncConfig({login:"Owner",gistId:"abc",interval:"daily"});assert.equal(syncTargetsMain(config,{owner:"ABC"}),true);assert.equal(syncTargetsMain(config,{owner:"def"}),false);assert.equal(syncTargetsMain(config,{}),false);});

test("private identity sharing is explicit and changes the sync generation identity",async()=>{const raw={login:"Alice",gistId:"abc",interval:"daily"};const disabled=normalizeSyncConfig(raw);const enabled=normalizeSyncConfig({...raw,allowPrivateSources:true});assert.equal(disabled.allowPrivateSources,false);assert.equal(normalizeSyncConfig({...raw,allowPrivateSources:"true"}).allowPrivateSources,false);assert.notEqual(syncIdentity(enabled),syncIdentity(disabled));});

const REV="a".repeat(40),NEW_REV="b".repeat(40);
function cycleMock({local="same",remote="same",baseline,revision=REV}={}){
  const events=[];let enabled=true;let now=100;let remoteState={revision,content:remote};let localState=local;
  const config={login:"alice",gistId:"abc",interval:"hourly",baselineHash:baseline,baselineRevision:baseline?REV:undefined};
  const deps={active:()=>enabled,now:()=>now,account:async()=>({login:"alice"}),local:async()=>{events.push("local");return localState;},snapshot:async()=>{events.push("snapshot");return {...remoteState};},beginWrite:async()=>{events.push("beginWrite");},upload:async(content,expected)=>{events.push("upload");assert.equal(expected,remoteState.revision);remoteState={revision:NEW_REV,content};return NEW_REV;},hash:async(v)=>v,privateSources:()=>false};
  return {events,config,deps,disable:()=>{enabled=false;},setLocal:v=>{localState=v;},setRemote:v=>{remoteState=v;},advance:v=>{now+=v;}};
}
test("mock sync no-op and exact-lease upload confirm the remote before recording baseline",async()=>{
  const same=cycleMock();assert.equal((await syncCycle(same.config,same.deps)).status,"synced");assert.ok(!same.events.includes("upload"));
  const changed=cycleMock({local:"new",remote:"old",baseline:"old"});
  const result=await syncCycle(changed.config,changed.deps);
  assert.equal(result.status,"synced");assert.equal(result.baselineRevision,NEW_REV);assert.equal(result.baselineHash,"new");
  assert.deepEqual(changed.events,["local","snapshot","local","beginWrite","local","upload","snapshot","local"]);
});
test("mock sync stops incoming and divergent edits, private data and account changes",async()=>{
  for(const [local,remote,baseline,status] of [["a","b",undefined,"review"],["a","b","a","incoming"],["b","c","a","conflict"]]){
    const mock=cycleMock({local,remote,baseline});assert.equal((await syncCycle(mock.config,mock.deps)).status,status);assert.ok(!mock.events.includes("upload"));
  }
  const mock=cycleMock();mock.deps.privateSources=()=>true;
  assert.equal((await syncCycle(mock.config,mock.deps)).status,"error");assert.deepEqual(mock.events,["local"]);
  const other=cycleMock();other.deps.account=async()=>({login:"bob"});
  assert.equal((await syncCycle(other.config,other.deps)).status,"error");assert.deepEqual(other.events,[]);
});
test("mock cancellation, concurrent local edit and stale revision never blindly retry",async()=>{
  const cancelled=cycleMock({local:"b",remote:"a",baseline:"a"});
  cancelled.deps.snapshot=async()=>{cancelled.disable();return {revision:REV,content:"a"};};
  assert.equal(await syncCycle(cancelled.config,cancelled.deps),undefined);assert.ok(!cancelled.events.includes("upload"));
  const changed=cycleMock({local:"b",remote:"a",baseline:"a"});let reads=0;
  changed.deps.local=async()=>++reads===1?"b":"c";
  assert.equal((await syncCycle(changed.config,changed.deps)).status,"idle");assert.ok(!changed.events.includes("upload"));
  const stale=cycleMock({local:"b",remote:"a",baseline:"a"});stale.deps.upload=async()=>{throw new Error("revision changed");};
  const result=await syncCycle(stale.config,stale.deps);assert.equal(result.status,"review");assert.equal(result.failures,1);assert.equal(result.lastChecked,100);
  assert.equal(syncDue({...stale.config,...result},100+7200000),false);
});
test("restoring any catalog requires review; changing the main Gist revokes previous opt-in",()=>{
  const config={login:"alice",gistId:"abc",interval:"hourly",baselineHash:"a".repeat(64),baselineRevision:REV,status:"synced"};
  const restored=syncAfterRestore(config);assert.equal(restored.baselineHash,undefined);assert.equal(restored.baselineRevision,undefined);assert.equal(restored.status,"review");assert.equal(syncDue(restored,1e12),false);
  assert.equal(syncDecision("old","new",restored.baselineHash),"review");
  assert.equal(syncForSelection(config,"alice",{alice:"abc"}).gistId,"abc");
  assert.equal(syncForSelection(config,"alice",{alice:"def"}),null);
  assert.equal(syncForSelection(config,"bob",{alice:"abc"}),null);
});

test("checking an unresolved sync never writes even if the remote reverted to its baseline",async()=>{
  for(const status of ["review","incoming","conflict"]){
    const mock=cycleMock({local:"new",remote:"old",baseline:"old"});
    assert.equal((await syncCycle({...mock.config,status},mock.deps)).status,"review");
    assert.ok(!mock.events.includes("upload"));
  }
  const same=cycleMock({local:"new",remote:"new",baseline:"old"});
  assert.equal((await syncCycle({...same.config,status:"review"},same.deps)).status,"synced");
  assert.ok(!same.events.includes("upload"));
});
test("an ambiguous upload outcome pauses scheduling until reconciliation",async()=>{
  const mock=cycleMock({local:"new",remote:"old",baseline:"old"});
  mock.deps.upload=async()=>{mock.setRemote({revision:NEW_REV,content:"new"});throw Error("connection interrupted");};
  const result=await syncCycle(mock.config,mock.deps);
  assert.equal(result.status,"review");
  assert.equal(syncDue({...mock.config,...result},1e12),false);
  assert.equal((await syncCycle({...mock.config,...result},mock.deps)).status,"synced");
});

test("cancelled automatic push keeps a durable review and cannot silently retry",async()=>{
 const mock=cycleMock({local:"new",remote:"old",baseline:"old"});
 let persisted;
 mock.deps.beginWrite=async(content,revision)=>{persisted={status:"writing",pendingWrite:{revision,contentHash:"b".repeat(64),startedAt:100}};};
 mock.deps.upload=async()=>{assert.equal(persisted.status,"writing");mock.disable();throw Error("cancelled");};
 assert.equal(await syncCycle(mock.config,mock.deps),undefined);
 assert.ok(persisted);
 const restarted=cycleMock({local:"new",remote:"old",baseline:"old"});
 const config={...restarted.config,...persisted};
 assert.equal(syncDue(config,1e12),false);
 const checked=await syncCycle(config,restarted.deps);
 assert.equal(checked.status,"review");
 assert.ok(!restarted.events.includes("upload"));
 restarted.setRemote({revision:NEW_REV,content:"new"});
 const reconciled=await syncCycle(config,restarted.deps);
 assert.equal(reconciled.status,"synced");
 assert.equal(reconciled.pendingWrite,undefined);
});
test("failure to persist review cannot enter a native write",async()=>{
 const mock=cycleMock({local:"new",remote:"old",baseline:"old"});
 mock.deps.beginWrite=async()=>{throw Error("settings write failed");};
 assert.equal((await syncCycle(mock.config,mock.deps)).status,"review");
 assert.ok(!mock.events.includes("upload"));
});

test("legacy malformed baseline and unexpected status require explicit review",()=>{
 const raw={login:"alice",gistId:"abc",interval:"daily",baselineHash:"a".repeat(64),status:"synced"};
 const config=normalizeSyncConfig(raw);
 assert.equal(config.status,"review");assert.equal(config.baselineHash,undefined);
 assert.equal(syncDue(config,1e12),false);
 assert.equal(normalizeSyncConfig({...raw,baselineRevision:REV,status:"unexpected"}).status,"review");
 assert.equal(syncTargetsMain({...config,login:"constructor"},{}),false);
 assert.equal(syncTargetsMain(config,{alice:17}),false);
});
test("local edits while durable write review is being saved do not upload stale content",async()=>{
 const mock=cycleMock({local:"new",remote:"old",baseline:"old"});
 mock.deps.beginWrite=async()=>{mock.setLocal("changed-during-review");};
 const result=await syncCycle(mock.config,mock.deps);
 assert.equal(result.status,"idle");assert.equal(result.pendingWrite,undefined);
 assert.ok(!mock.events.includes("upload"));
});


test("a newer remote revision with the same portable projection cannot authorize an upload",async()=>{
  const changed=cycleMock({local:"new",remote:"old",baseline:"old",revision:NEW_REV});
  const result=await syncCycle(changed.config,changed.deps);
  assert.equal(result.status,"review");
  assert.match(result.error,/revision changed/);
  assert.ok(!changed.events.includes("beginWrite"));
  assert.ok(!changed.events.includes("upload"));
  assert.equal(syncDue({...changed.config,...result},1e12),false);
  // A no-write reconciliation can safely adopt a newer revision when both projections agree.
  const equal=cycleMock({local:"old",remote:"old",baseline:"old",revision:NEW_REV});
  const synced=await syncCycle(equal.config,equal.deps);
  assert.equal(synced.status,"synced");
  assert.equal(synced.baselineRevision,NEW_REV);
  assert.ok(!equal.events.includes("upload"));
});

test("scheduled Gist reads require explicit consent for private identities in the remote snapshot",async()=>{
 const mock=cycleMock({local:"new",remote:"private",baseline:"private"});
 mock.deps.privateSources=content=>content==="private";
 const denied=await syncCycle(mock.config,mock.deps);
 assert.equal(denied.status,"error");
 assert.ok(!mock.events.includes("beginWrite"));
 assert.ok(!mock.events.includes("upload"));
});
test("invalid scheduling clocks and newline-terminated account identifiers cannot authorize work",()=>{
 const raw={login:"alice",gistId:"abc",interval:"daily"};
 const config=normalizeSyncConfig(raw);
 for(const clock of [NaN,Infinity,-1,1.5,8640000000000001])assert.equal(syncDue(config,clock),false);
 assert.equal(normalizeSyncConfig({...raw,login:"alice\n"}),null);
 assert.equal(normalizeSyncConfig({...raw,gistId:"abc\n"}),null);
 assert.equal(normalizeSyncConfig({...raw,lastChecked:1.5}).lastChecked,undefined);
});


test("automatic changes must settle before remote access, including restart and clock rollback",async()=>{
 const old="a".repeat(64),next="b".repeat(64),newer="c".repeat(64);
 const mock=cycleMock({local:next,remote:old,baseline:old});
 let config={...mock.config,lastChecked:0};
 const first=await syncCycle(config,mock.deps,true);
 assert.equal(first.status,"idle");assert.deepEqual(mock.events,["local"]);
 config=normalizeSyncConfig({...config,...first});
 assert.equal(syncDue(config,60099),false);assert.equal(syncDue(config,60100),true);
 mock.advance(60000);mock.setLocal(newer);
 const changed=await syncCycle(config,mock.deps,true);
 assert.equal(changed.pendingChange.hash,newer);assert.ok(!mock.events.includes("snapshot"));
 config=normalizeSyncConfig({...config,...changed});
 mock.advance(-60001);
 assert.equal(syncDue(config,99),true);
 const rolled=await syncCycle(config,mock.deps,true);assert.equal(rolled.pendingChange.observedAt,99);
 config=normalizeSyncConfig({...config,...rolled});
 mock.advance(60000);
 const result=await syncCycle(config,mock.deps,true);
 assert.equal(result.status,"synced");assert.equal(result.baselineHash,newer);
 assert.equal(mock.events.filter(e=>e==="upload").length,1);
 assert.equal(syncAfterRestore(config).pendingChange,undefined);
});
test("manual check bypasses debounce but not a remote conflict; failures retain interval backoff",async()=>{
 const old="a".repeat(64),next="b".repeat(64),remote="c".repeat(64);
 const mock=cycleMock({local:next,remote,baseline:old});
 assert.equal((await syncCycle(mock.config,mock.deps)).status,"conflict");
 assert.ok(!mock.events.includes("upload"));
 const config=normalizeSyncConfig({...mock.config,lastChecked:100,failures:1,pendingChange:{hash:next,observedAt:100}});
 assert.equal(config.pendingChange,undefined);assert.equal(syncDue(config,60100),false);
});

test("same projection after a write is not evidence for a different remote revision",async()=>{
 const mock=cycleMock({local:"new",remote:"old",baseline:"old"});
 mock.deps.upload=async content=>{mock.setRemote({revision:"c".repeat(40),content});return NEW_REV;};
 const result=await syncCycle(mock.config,mock.deps);
 assert.equal(result.status,"review");assert.equal(result.baselineRevision,undefined);assert.equal(syncDue({...mock.config,...result},1e12),false);
});
test("local edits during a verified upload queue the new change without falsifying the written baseline",async()=>{
 const old="a".repeat(64),next="b".repeat(64),newer="c".repeat(64);
 const mock=cycleMock({local:next,remote:old,baseline:old});
 mock.deps.upload=async content=>{mock.setRemote({revision:NEW_REV,content});mock.setLocal(newer);return NEW_REV;};
 const result=await syncCycle(mock.config,mock.deps);
 assert.equal(result.status,"idle");assert.equal(result.baselineHash,next);assert.equal(result.baselineRevision,NEW_REV);
 assert.deepEqual(result.pendingChange,{hash:newer,observedAt:100});
 assert.equal(syncDue(normalizeSyncConfig({...mock.config,...result}),60100),true);
});
test("a local edit during initial no-op cannot authorize a new baseline",async()=>{
 const mock=cycleMock();
 mock.deps.snapshot=async()=>{mock.setLocal("changed");return {revision:REV,content:"same"};};
 const result=await syncCycle(mock.config,mock.deps);
 assert.equal(result.status,"review");assert.equal(result.baselineHash,undefined);assert.ok(!mock.events.includes("upload"));
});
test("lost or malformed write revision cannot be acknowledged as synced",async()=>{
 const mock=cycleMock({local:"new",remote:"old",baseline:"old"});
 mock.deps.upload=async content=>{mock.setRemote({revision:NEW_REV,content});return undefined;};
 const result=await syncCycle(mock.config,mock.deps);
 assert.equal(result.status,"review");assert.match(result.error,/exact verified revision/);
});

test("new private evidence during local recheck cannot dispatch automatic upload",async()=>{
 for(const boundary of [2,3]){
  const mock=cycleMock({local:"new",remote:"old",baseline:"old"});let reads=0;
  mock.deps.local=async()=>++reads>=boundary?"private":"new";
  mock.deps.privateSources=content=>content==="private";
  const result=await syncCycle(mock.config,mock.deps);
  assert.equal(result.status,boundary===2?"error":"review");
  assert.match(result.error,/separate Gist synchronization consent/);
  assert.ok(!mock.events.includes("upload"));
  assert.equal(mock.events.includes("beginWrite"),boundary===3);
 }
});
