import test from "node:test";
import assert from "node:assert/strict";
import {watchForInstalledVersion} from "../src/lib/installedDetection.ts";
const source={id:"a",repo:"github.com/a/b",appIdentifier:"app",version:"2.0.0"};
test("an update watcher waits for the intended version rather than accepting an older installation",async()=>{
  const versions=["1.0.0","1.0.0","2.0.0"];let calls=0;
  const result=await watchForInstalledVersion(source,{invoke:async()=>versions[calls++],expectedVersion:"2.0.0",attempts:3,sleep:async()=>{}});
  assert.equal(result.installedVersion,"2.0.0");assert.equal(result.attempts,3);
  const old=await watchForInstalledVersion(source,{invoke:async()=>"1.0.0",expectedVersion:"2.0.0",attempts:2,sleep:async()=>{}});
  assert.equal(old.detected,false);
});
test("a cancelled detection does not commit a late successful result",async()=>{
  let cancelled=false;
  const result=await watchForInstalledVersion(source,{invoke:async()=>{cancelled=true;return "2.0.0";},expectedVersion:"2.0.0",isCancelled:()=>cancelled,attempts:1});
  assert.equal(result.detected,false);assert.equal(result.cancelled,true);
});
