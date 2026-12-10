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
