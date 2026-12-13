import test from "node:test";
import assert from "node:assert/strict";
import {OptionalIconQueue} from "../src/lib/optionalIconQueue.ts";
test("optional icon requests coalesce and bound independent work",async()=>{
 const q=new OptionalIconQueue(1,2);
 let release!:(v:string|null)=>void;
 const first=q.request("a",()=>new Promise(resolve=>{release=resolve;}));
 assert.equal(q.request("a",async()=>"wrong"),first);
 let calls=0;
 const second=q.request("b",async()=>{calls++;return "b";});
 assert.equal(await q.request("c",async()=>"c"),null);
 assert.equal(calls,0);
 release("a");
 assert.equal(await first,"a");assert.equal(await second,"b");assert.equal(calls,1);
});
test("negative results expire and failed loaders do not reject release callers",async()=>{
 let time=0,calls=0;
 const q=new OptionalIconQueue(1,2,100,()=>time);
 assert.equal(await q.request("a",async()=>{calls++;throw Error("offline");}),null);
 assert.equal(await q.request("a",async()=>{calls++;return "icon";}),null);
 assert.equal(calls,1);
 time=101;await Promise.resolve();
 assert.equal(await q.request("a",async()=>{calls++;return "icon";}),"icon");
 assert.equal(calls,2);
});
