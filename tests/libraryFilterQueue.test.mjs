import test from "node:test";
import assert from "node:assert/strict";
import {createLibraryFilterQueue,filterRevision} from "../src/lib/libraryFilterQueue.ts";
const deferred=()=>{let resolve;const promise=new Promise(r=>{resolve=r;});return {promise,resolve};};
test("debounced edits retain the reviewed revision and do not overwrite a concurrent restore",async()=>{
  let saved={name:"old"},failures=[],writes=0;
  const queue=createLibraryFilterQueue(()=>saved,async(expected,value)=>{
    writes++;if(filterRevision(saved)!==expected)throw Error("conflict");saved=value;
  },(error,committed)=>failures.push([error.message,committed]));
  queue.review();queue.schedule({name:"draft"});saved={name:"restored"};queue.schedule({name:"new draft"});
  await queue.flush();
  assert.equal(writes,1);assert.deepEqual(saved,{name:"restored"});
  assert.deepEqual(failures,[["conflict",{name:"restored"}]]);
  assert.deepEqual(queue.review(),saved);
});
test("a successor is bound to the exact successfully committed predecessor",async()=>{
  let saved={name:"old"},writes=[];const gate=deferred();
  const queue=createLibraryFilterQueue(()=>saved,async(expected,value)=>{
    if(!writes.length)await gate.promise;
    assert.equal(expected,filterRevision(saved));writes.push(value);saved=value;
  },error=>assert.fail(String(error)));
  queue.review();queue.schedule({name:"one"});const first=queue.flush();
  queue.schedule({name:"two"});assert.deepEqual(queue.review(),{name:"two"});
  gate.resolve();await first;
  assert.deepEqual(writes,[{name:"one"},{name:"two"}]);assert.deepEqual(saved,{name:"two"});
});
test("a failed predecessor discards dependent drafts and restores committed view; later edit may retry",async()=>{
  let saved={name:"old"},writes=0,failures=[];const gate=deferred();
  const queue=createLibraryFilterQueue(()=>saved,async(expected,value)=>{
    if(++writes===1){await gate.promise;throw Error("disk");}
    assert.equal(expected,filterRevision(saved));saved=value;
  },(error,committed)=>failures.push([error.message,committed]));
  queue.review();queue.schedule({name:"one"});const first=queue.flush();
  queue.schedule({name:"two"});gate.resolve();await first;
  assert.equal(writes,1);assert.deepEqual(failures,[["disk",{name:"old"}]]);
  queue.schedule({name:"retry"});await queue.flush();assert.deepEqual(saved,{name:"retry"});
});
test("unrelated writes do not invalidate the reviewed filter value",async()=>{
  let settings={filters:{name:"old"},other:0};
  const queue=createLibraryFilterQueue(()=>settings.filters,async(expected,value)=>{
    assert.equal(expected,filterRevision(settings.filters));settings={...settings,filters:value};
  },error=>assert.fail(String(error)));
  queue.review();queue.schedule({name:"new"});settings.other=1;await queue.flush();
  assert.deepEqual(settings,{filters:{name:"new"},other:1});
});
