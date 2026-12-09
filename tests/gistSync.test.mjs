import test from "node:test";import assert from "node:assert/strict";
import {fingerprintBackup,runSync,syncDue,decideSync} from "../src/lib/gistSync.ts";
const content=(name,date="2026-01-01")=>JSON.stringify({format:"updainium-backup",version:2,exportedAt:date,settings:{backgroundEnabled:false,startOnLogin:false},sources:[{id:"a",repo:"a/"+name,url:"https://github.com/a/"+name}]});
test("backup fingerprint ignores export time, not catalog edits",async()=>{assert.equal(await fingerprintBackup(content("b")),await fingerprintBackup(content("b","2026-02-01")));assert.notEqual(await fingerprintBackup(content("b")),await fingerprintBackup(content("c")));});
test("sync no-op, uploads only unchanged remote revision, stops on remote changes and cancellation",async()=>{
 const base=content("b"),local=content("c"),revision="a".repeat(40),next="b".repeat(40);let writes=0,remote={login:"alice",revision,public:false,content:base};let current=true;
 const config={enabled:true,login:"alice",gistId:"abc",public:false,intervalMinutes:60,revision,fingerprint:await fingerprintBackup(base),lastAttempt:0,lastSync:0,failures:0,status:"ready"};
 const deps={now:()=>3600000,local:async()=>local,read:async()=>remote,write:async(body,expected)=>{assert.equal(expected,revision);writes++;remote={...remote,revision:next,content:body};},current:()=>current};
 assert.equal(syncDue(config,3599999),false);assert.equal(syncDue(config,3600000),true);
 const updated=await runSync(config,deps);assert.equal(updated.status,"ready");assert.equal(updated.revision,next);assert.equal(writes,1);
 await runSync(updated,deps);assert.equal(writes,1);
 remote={...remote,revision:"c".repeat(40),content:content("d")};
 assert.equal((await runSync(updated,deps)).status,"conflict");assert.equal(writes,1);
 current=false;assert.equal((await runSync(updated,deps)).status,"error");assert.equal(writes,1);
});
test("ambiguous write failures stop subsequent automatic work",async()=>{const base=content("b"),revision="a".repeat(40);const config={enabled:true,login:"alice",gistId:"abc",public:false,intervalMinutes:60,revision,fingerprint:await fingerprintBackup(base),lastAttempt:0,lastSync:0,failures:0,status:"ready"};const result=await runSync(config,{now:()=>1,local:async()=>content("c"),read:async()=>({login:"alice",public:false,revision,content:base}),write:async()=>{throw Error("connection");},current:()=>true});assert.equal(result.status,"conflict");assert.equal(syncDue(result,999999999,true),false);});
