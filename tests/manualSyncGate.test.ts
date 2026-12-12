import {test} from "node:test";
import assert from "node:assert/strict";
import {ManualSyncGate} from "../src/lib/manualSyncGate.ts";
test("manual operations reserve the gate before cancellation and serialize through failures",async()=>{
  const gate=new ManualSyncGate(),order:string[]=[];
  let finish!:()=>void;
  const hold=new Promise<void>(resolve=>{finish=resolve;});
  const first=gate.run(async()=>{order.push("stop1");},async()=>{order.push("first");await hold;throw Error("failed");});
  const second=gate.run(async()=>{order.push("stop2");},async()=>{order.push("second");return 2;});
  assert.equal(gate.busy,true);
  await Promise.resolve();await Promise.resolve();
  assert.deepEqual(order,["stop1","first"]);
  finish();
  await assert.rejects(first,/failed/);
  assert.equal(await second,2);
  assert.deepEqual(order,["stop1","first","stop2","second"]);
  assert.equal(gate.busy,false);
});
test("failed automatic cancellation releases the manual reservation without executing the action",async()=>{
  const gate=new ManualSyncGate();
  await assert.rejects(gate.run(async()=>{throw Error("cancel");},async()=>assert.fail("unexpected action")),/cancel/);
  assert.equal(gate.busy,false);
  assert.equal(await gate.run(async()=>{},async()=>7),7);
});
