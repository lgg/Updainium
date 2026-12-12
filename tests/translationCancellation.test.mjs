import test from "node:test";
import assert from "node:assert/strict";
import {withTranslationCancellation} from "../src/lib/translationCancellation.ts";
test("pre-cancelled translation never dispatches IPC",async()=>{
 const controller=new AbortController();controller.abort();let starts=0;
 await assert.rejects(withTranslationCancellation(controller.signal,async()=>++starts,()=>{}),/cancelled/);
 assert.equal(starts,0);
});
test("cancellation signals exactly once, retains ownership until settlement and rejects late success",async()=>{
 const controller=new AbortController();let cancelled=0,settled=false,complete;
 const operation=withTranslationCancellation(controller.signal,()=>new Promise(resolve=>{complete=resolve;}),()=>{cancelled++;});
 const result=assert.rejects(operation,/cancelled/).then(()=>{settled=true;});
 controller.abort();controller.abort();await Promise.resolve();
 assert.equal(cancelled,1);assert.equal(settled,false);
 complete("late result");await result;assert.equal(settled,true);
});
test("completed request removes abort handler and preserves the result",async()=>{
 const controller=new AbortController();let cancelled=0;
 assert.equal(await withTranslationCancellation(controller.signal,async()=>42,()=>{cancelled++;}),42);
 controller.abort();assert.equal(cancelled,0);
});
