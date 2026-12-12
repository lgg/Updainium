import test from "node:test";
import assert from "node:assert/strict";
import {SnackbarQueue} from "../src/lib/snackbarQueue.ts";
const info=message=>({message,kind:"info",timeout:5000}),error=message=>({message,kind:"error",timeout:6000});
test("progress never replaces an actionable error and repeated errors coalesce",()=>{
 const q=new SnackbarQueue();q.push(error("failed"),false);
 q.push(info("progress"),false);q.push(error("failed"),false);q.push(error("second"),false);
 assert.equal(q.current.message,"failed");assert.equal(q.pendingErrors,1);
 q.dismiss();assert.equal(q.current.message,"second");
 q.dismiss();assert.equal(q.current.message,"progress");
});
test("held notification is not replaced; pending error takes precedence when released",()=>{
 const q=new SnackbarQueue();q.push(info("focused"),false);q.push(error("failed"),true);
 assert.equal(q.current.message,"focused");q.release();assert.equal(q.current.message,"failed");
});
test("queue is bounded and explicitly counts overflow",()=>{
 const q=new SnackbarQueue();q.push(error("first"),false);
 for(let i=0;i<25;i++)q.push(error("failure "+i),false);
 assert.equal(q.pendingErrors,20);assert.equal(q.overflow,5);
});
