import test from "node:test";
import assert from "node:assert/strict";
import {boundedObservation,ObservationTimeout} from "../src/lib/boundedObservation.ts";

test("successful observations return exact values and propagate native errors",async()=>{
  assert.equal(await boundedObservation(async()=>42,1000),42);
  await assert.rejects(boundedObservation(async()=>{throw Error("native error");},1000),/native error/);
});
test("a hung observation releases the caller and ignores late resolution",async()=>{
  let complete!:(v:string)=>void;
  const native=new Promise<string>(resolve=>{complete=resolve;});
  await assert.rejects(boundedObservation(()=>native,10),ObservationTimeout);
  complete("late result");
  assert.equal(await native,"late result");
});
test("late native rejection is observed rather than an unhandled rejection",async()=>{
  let reject!:(error:Error)=>void;
  const native=new Promise<never>((_,fail)=>{reject=fail;});
  await assert.rejects(boundedObservation(()=>native,10),ObservationTimeout);
  reject(Error("late native failure"));
  await new Promise(resolve=>setImmediate(resolve));
});
test("an invalid or exhausted budget never dispatches a native request",async()=>{
  let calls=0;
  for(const ms of [0,-1,NaN,Infinity])await assert.rejects(boundedObservation(async()=>++calls,ms),ObservationTimeout);
  assert.equal(calls,0);
});
