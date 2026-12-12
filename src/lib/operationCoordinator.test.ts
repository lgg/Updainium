import {test} from "node:test";import assert from "node:assert/strict";import {OperationCoordinator} from "./operationCoordinator.ts";
test("queue serializes different apps, rejects duplicates, cancels pending",async()=>{const q=new OperationCoordinator(2);let release!:()=>void;const events:string[]=[];const a=q.run("a","install",async()=>{events.push("a");await new Promise<void>(r=>release=r);});const b=q.run("b","update",async()=>{events.push("b");});const c=q.run("c","rollback",async()=>{events.push("c");});await assert.rejects(q.run("a","install",async()=>{}));assert.equal(q.cancelQueued("c"),true);await assert.rejects(c);assert.deepEqual(events,["a"]);release();await Promise.all([a,b]);assert.deepEqual(events,["a","b"]);});

test("queue cancellation requires the submitting owner",async()=>{
 const queue=new OperationCoordinator();let release!:()=>void;
 const active=queue.run("active","install",()=>new Promise<void>(resolve=>{release=resolve;}));
 const owner=Symbol("owner"),other=Symbol("other");
 const pending=queue.run("pending","install",async()=>42,owner);
 assert.equal(queue.cancelQueued("pending",other),false);assert.equal(queue.cancelQueued("pending"),false);
 release();await active;assert.equal(await pending,42);
});

test("zero-capacity queue permits one active operation but never a waiting operation",async()=>{
 const q=new OperationCoordinator(0);let finish!:()=>void;
 const first=q.run("app","install",()=>new Promise<void>(resolve=>{finish=resolve;}));
 await assert.rejects(q.run("other","install",async()=>{}),/full/);
 await assert.rejects(q.run("bad\n","install",async()=>{}),/Invalid/);
 finish();await first;
 assert.equal(await q.run("other","update",async()=>42),42);
 for(const capacity of [-1,NaN,Infinity,1.5,1001])assert.throws(()=>new OperationCoordinator(capacity));
});
test("failed execution releases the queue and snapshot mutations do not alter ownership",async()=>{
 const q=new OperationCoordinator();let reject!: (e:Error)=>void;
 const first=q.run("a","update",()=>new Promise<void>((_,r)=>{reject=r;}));
 const second=q.run("b","install",async()=>7);
 const snapshot=q.snapshot;snapshot.queued[0].id="other";snapshot.active!.id="other";
 assert.equal(q.cancelQueued("other"),false);
 reject(Error("failed"));await assert.rejects(first,/failed/);
 assert.equal(await second,7);assert.deepEqual(q.snapshot,{active:null,queued:[]});
});
