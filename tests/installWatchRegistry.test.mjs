import test from "node:test";
import assert from "node:assert/strict";
import {createInstallWatchRegistry,installWatchWindow} from "../src/lib/installWatchRegistry.ts";
const deferred=()=>{let resolve;const promise=new Promise(r=>{resolve=r;});return {promise,resolve};};
const settle=()=>new Promise(resolve=>setImmediate(resolve));
test("same attempt coalesces and replacement waits for original worker to settle",async()=>{
  const registry=createInstallWatchRegistry(2,error=>assert.fail(String(error)));
  const gate=deferred(),calls=[];
  registry.submit("a","old",async cancelled=>{calls.push("old");await gate.promise;assert.equal(cancelled(),true);});
  registry.submit("a","old",async()=>assert.fail("duplicate"));
  await settle();
  registry.submit("a","new",async cancelled=>{assert.equal(cancelled(),false);calls.push("new");});
  registry.submit("b","other",async()=>{calls.push("other");});
  await settle();assert.deepEqual(calls,["old","other"]);
  gate.resolve();await settle();assert.deepEqual(calls,["old","other","new"]);
});
test("global concurrency is bounded and cancelling queued work does not dispatch it",async()=>{
  const registry=createInstallWatchRegistry(1,error=>assert.fail(String(error)));
  const gate=deferred(),calls=[];
  registry.submit("a","one",async()=>{calls.push("a");await gate.promise;});
  registry.submit("b","two",async()=>{calls.push("b");});
  registry.submit("c","three",async()=>{calls.push("c");});
  registry.cancel("b");await settle();assert.deepEqual(calls,["a"]);
  gate.resolve();await settle();assert.deepEqual(calls,["a","c"]);
});
test("application shutdown invalidates active work and drops pending work",async()=>{
  const registry=createInstallWatchRegistry(1,error=>assert.fail(String(error)));
  const gate=deferred();
  registry.submit("a","one",async cancelled=>{await gate.promise;assert.equal(cancelled(),true);});
  registry.submit("b","two",async()=>assert.fail("queued work after stop"));
  await settle();registry.stop();gate.resolve();await settle();
});

test("restart preserves original polling budget and allows only one short bound readback for an expired attempt",()=>{
  assert.deepEqual(installWatchWindow(1000,2000,true,true),{mode:"poll",deadline:601000});
  assert.deepEqual(installWatchWindow(1000,600999,true,true),{mode:"poll",deadline:601000});
  assert.equal(installWatchWindow(1000,601000,false,true),undefined);
  assert.equal(installWatchWindow(1000,601000,true,false),undefined);
  assert.deepEqual(installWatchWindow(1000,601000,true,true),{mode:"readback",deadline:631000});
  assert.equal(installWatchWindow(1000,999,true,true),undefined);
  assert.equal(installWatchWindow(NaN,1000,true,true),undefined);
});
