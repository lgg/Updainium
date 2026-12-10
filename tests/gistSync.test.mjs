import test from "node:test";
import assert from "node:assert/strict";
import { normalizeSyncConfig, syncDue, syncDecision, backupHash } from "../src/lib/gistSync.ts";
import { createBackup } from "../src/lib/backup.ts";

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
test("hash ignores timestamps and local permissions but changes with portable catalog",async()=>{
  const backup=createBackup({sources:[{id:"a",repo:"a/b",url:"https://github.com/a/b"}],backgroundEnabled:true,plugins:{gistSync:{token:"secret"},favorites:["a"]}});
  const a=JSON.stringify(backup);
  const b=JSON.stringify({...backup,exportedAt:"2026-01-01",settings:{...backup.settings,startOnLogin:true}});
  assert.equal(await backupHash(a),await backupHash(b));
  assert.notEqual(await backupHash(a),await backupHash(JSON.stringify({...backup,sources:[]})));
  assert.ok(!a.includes("secret"));
});

test("portable hash is independent of device-local app IDs and ordering",async()=>{
const sources=[{id:"a",repo:"a/b",url:"https://github.com/a/b"},{id:"b",repo:"a/c",url:"https://github.com/a/c"}];
const first=createBackup({sources,backgroundEnabled:false,plugins:{favorites:["a"],libraryOrganization:{categories:["Tools"],assignments:{a:["Tools"]},tags:{b:["work"]}},updateChecks:{apps:{a:{interval:"daily"}}}}});
const second=createBackup({sources:[{...sources[1],id:"local-b"},{...sources[0],id:"local-a"}],backgroundEnabled:false,plugins:{favorites:["local-a"],libraryOrganization:{categories:["Tools"],assignments:{"local-a":["Tools"]},tags:{"local-b":["work"]}},updateChecks:{apps:{"local-a":{interval:"daily"}}}}});
assert.equal(await backupHash(JSON.stringify(first)),await backupHash(JSON.stringify(second)));});


test("automatic sync is tied to the selected main backup", async()=>{const {syncTargetsMain,normalizeSyncConfig}=await import("../src/lib/gistSync.ts");const config=normalizeSyncConfig({login:"Owner",gistId:"abc",interval:"daily"});assert.equal(syncTargetsMain(config,{owner:"ABC"}),true);assert.equal(syncTargetsMain(config,{owner:"def"}),false);assert.equal(syncTargetsMain(config,{}),false);});

test("private identity sharing is explicit and changes the sync generation identity",async()=>{const {syncIdentity}=await import("../src/lib/gistSync.ts");const raw={login:"Alice",gistId:"abc",interval:"daily"};const disabled=normalizeSyncConfig(raw);const enabled=normalizeSyncConfig({...raw,allowPrivateSources:true});assert.equal(disabled.allowPrivateSources,false);assert.equal(normalizeSyncConfig({...raw,allowPrivateSources:"true"}).allowPrivateSources,false);assert.notEqual(syncIdentity(enabled),syncIdentity(disabled));});

import {syncCycle,syncAfterRestore,syncForSelection} from "../src/lib/gistSync.ts";
const REV="a".repeat(40),NEW_REV="b".repeat(40);
function cycleMock({local="same",remote="same",baseline,revision=REV}={}){
  const events=[];let enabled=true;let now=100;let remoteState={revision,content:remote};let localState=local;
  const config={login:"alice",gistId:"abc",interval:"hourly",baselineHash:baseline};
  const deps={active:()=>enabled,now:()=>now,account:async()=>({login:"alice"}),local:async()=>{events.push("local");return localState;},snapshot:async()=>{events.push("snapshot");return {...remoteState};},beginWrite:async()=>{events.push("beginWrite");},upload:async(content,expected)=>{events.push("upload");assert.equal(expected,remoteState.revision);remoteState={revision:NEW_REV,content};},hash:async(v)=>v,privateSources:()=>false};
  return {events,config,deps,disable:()=>{enabled=false;},setLocal:v=>{localState=v;},setRemote:v=>{remoteState=v;},advance:v=>{now+=v;}};
}
test("mock sync no-op and exact-lease upload confirm the remote before recording baseline",async()=>{
  const same=cycleMock();assert.equal((await syncCycle(same.config,same.deps)).status,"synced");assert.ok(!same.events.includes("upload"));
  const changed=cycleMock({local:"new",remote:"old",baseline:"old"});
  const result=await syncCycle(changed.config,changed.deps);
  assert.equal(result.status,"synced");assert.equal(result.baselineRevision,NEW_REV);assert.equal(result.baselineHash,"new");
  assert.deepEqual(changed.events,["local","snapshot","local","beginWrite","upload","snapshot"]);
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
