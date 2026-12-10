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
