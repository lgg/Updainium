import test from "node:test";
import assert from "node:assert/strict";
import {confirmManualGistWrite} from "../src/lib/manualGistConfirmation.ts";
const digest=value=>value.repeat(64),revision="a".repeat(40);
const config={login:"owner",gistId:"abc",interval:"daily"};
function deps(options={}){
 return {active:()=>true,now:()=>1700000000000,snapshot:async()=>({revision,content:"a"}),local:async()=>"a",hash:async content=>digest(content),privateSources:content=>content==="p",...options};
}
test("manual backup confirmation does not report newer local content as synchronized",async()=>{
 const result=await confirmManualGistWrite(config,"a",revision,deps({local:async()=>"b"}));
 assert.equal(result.status,"idle");assert.equal(result.baselineHash,digest("a"));assert.equal(result.baselineRevision,revision);
 assert.deepEqual(result.pendingChange,{hash:digest("b"),observedAt:1700000000000});
 const equal=await confirmManualGistWrite(config,"a",revision,deps());assert.equal(equal.status,"synced");
});
test("manual confirmation refuses a superseding remote revision or different contents",async()=>{
 await assert.rejects(confirmManualGistWrite(config,"a",revision,deps({snapshot:async()=>({revision:"b".repeat(40),content:"a"})})),/revision changed/);
 await assert.rejects(confirmManualGistWrite(config,"a",null,deps()),/no verified/);
 const result=await confirmManualGistWrite(config,"a",revision,deps({snapshot:async()=>({revision,content:"b"})}));
 assert.equal(result.status,"conflict");assert.equal(result.baselineHash,undefined);
});
test("disconnection during local confirmation produces no stale patch",async()=>{
 let active=true;
 const result=await confirmManualGistWrite(config,"a",revision,deps({active:()=>active,local:async()=>{active=false;return "b";}}));
 assert.equal(result,undefined);
});
test("new private local source is not treated as an ordinary pending upload",async()=>{
 const result=await confirmManualGistWrite(config,"a",revision,deps({local:async()=>"b",privateSources:()=>true}));
 assert.equal(result.status,"error");assert.equal(result.pendingChange,undefined);assert.equal(result.baselineHash,digest("a"));
});

test("a manual private backup does not enable automatic sync without separate consent",async()=>{
 const result=await confirmManualGistWrite(config,"a",revision,deps({local:async()=>"b",privateSources:content=>content==="a"}));
 assert.equal(result.status,"error");assert.equal(result.pendingChange,undefined);
 const allowed=await confirmManualGistWrite({...config,allowPrivateSources:true},"a",revision,deps({privateSources:()=>true}));
 assert.equal(allowed.status,"synced");
});
