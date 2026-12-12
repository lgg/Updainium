import {test} from "node:test";
import assert from "node:assert/strict";
import {runBatchOperation,type BatchProgress} from "../src/lib/batchOperations.ts";
test("batch continues after failures and preserves exact results and progress",async()=>{
  const progress:BatchProgress[]=[];
  const summary=await runBatchOperation(["a","b","a","c","d"],async id=>{
    if(id==="b")throw Error("failed");
    if(id==="c")return {sourceId:id,ok:false,skipped:true};
    if(id==="d")return {sourceId:"wrong",ok:true};
    return {sourceId:id,ok:true};
  },item=>progress.push(item));
  assert.deepEqual([summary.total,summary.completed,summary.failed,summary.skipped],[4,1,2,1]);
  assert.deepEqual(summary.results.map(item=>item.sourceId),["a","b","c","d"]);
  assert.deepEqual(progress.map(item=>item.status),["completed","failed","skipped","failed"]);
  assert.equal(progress.at(-1)?.completed,4);
});

test("observer rejection and mutation cannot abort a batch or overwrite a recorded result",async()=>{
  const result={sourceId:"a",ok:true};
  const summary=await runBatchOperation(["a","b","c"],async id=>{
    if(id==="a")return result;
    if(id==="b"){result.ok=false;return {sourceId:id,ok:true,skipped:true};}
    return {sourceId:id,ok:true};
  },async p=>{p.completed=999;throw Error("UI disconnected");});
  assert.deepEqual([summary.completed,summary.failed,summary.skipped],[2,0,1]);
  assert.equal(summary.results[0].ok,true);
});

test("invalid or oversized selections are rejected before invoking any operation",async()=>{
 const execute=async(id:string)=>{assert.fail("invalid selection must not execute "+id);return {sourceId:id,ok:true};};
 await assert.rejects(runBatchOperation(["a","b\n"],execute),/Invalid batch/);
 await assert.rejects(runBatchOperation(Array.from({length:1001},(_,i)=>"app"+i),execute),/catalog limit/);
 await assert.rejects(runBatchOperation(Array(10001).fill("a"),execute),/Invalid batch/);
});
