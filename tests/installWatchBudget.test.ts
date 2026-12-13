import assert from "node:assert/strict";
import test from "node:test";
import {watchForInstalledVersion} from "../src/lib/installedDetection.ts";
import type {TrackedSource} from "../src/lib/catalog.ts";

const source:TrackedSource={id:"fixture",repo:"owner/app",url:"https://github.com/owner/app",version:"2.0.0",assetName:"",assetUrl:"",checkedAt:"",error:"",appIdentifier:"app"};

test("installer watch backs off and does not poll after its absolute budget",async()=>{
  let now=0,calls=0;
  const delays:number[]=[];
  const result=await watchForInstalledVersion(source,{
    invoke:async <T>()=>{calls++;return "1.0.0" as T;},
    expectedVersion:"2.0.0",attempts:64,intervalMs:2500,maxIntervalMs:10000,maxDurationMs:18000,
    now:()=>now,sleep:async delay=>{delays.push(delay);now+=delay;}
  });
  assert.deepEqual(delays,[2500,2500,5000,5000,3000]);
  assert.equal(calls,5);
  assert.equal(result.attempts,5);
  assert.equal(result.detected,false);
  assert.equal(result.cancelled,false);
});

test("installer watch discards a matching response received at the deadline",async()=>{
  let now=0;
  const result=await watchForInstalledVersion(source,{
    invoke:async <T>()=>{now=100;return "2.0.0" as T;},
    expectedVersion:"2.0.0",maxDurationMs:100,now:()=>now
  });
  assert.equal(result.attempts,1);
  assert.equal(result.detected,false);
  assert.equal(result.installedVersion,null);
  assert.equal(result.source,source);
});

test("a hung native observation stops the watch without dispatching further queries",async()=>{
  let calls=0;
  let finish!:(value:unknown)=>void;
  const native=new Promise(resolve=>{finish=resolve;});
  const result=await watchForInstalledVersion(source,{
    invoke:<T>()=>{calls++;return native as Promise<T>;},
    expectedVersion:"2.0.0",attempts:64,intervalMs:1,maxDurationMs:1000,maxQueryDurationMs:10,
  });
  assert.equal(calls,1);
  assert.equal(result.timedOut,true);
  assert.equal(result.detected,false);
  assert.equal(result.installedVersion,null);
  finish("2.0.0");
  assert.equal(result.source,source);
});
