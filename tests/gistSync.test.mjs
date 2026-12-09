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
