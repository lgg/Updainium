import {test} from "node:test";
import assert from "node:assert/strict";
import {SourceChecks} from "../src/lib/sourceChecks.ts";

test("equal checks coalesce and a changed signature supersedes late results",async()=>{
  const checks=new SourceChecks();const events:string[]=[];
  let finish!:()=>void;
  const hold=new Promise<void>(resolve=>{finish=resolve;});
  let signature="old";
  const old=checks.run("app","old",{current:()=>signature==="old",execute:async current=>{events.push("old started");await hold;if(current())events.push("old applied");},finish:()=>events.push("old finished")});
  assert.equal(checks.run("app","old",{current:()=>true,execute:async()=>assert.fail("duplicate")}),old);
  await Promise.resolve();
  signature="new";
  const next=checks.run("app","new",{current:()=>signature==="new",execute:async current=>{assert.equal(current(),true);events.push("new applied");},finish:()=>events.push("new finished")});
  assert.equal(checks.pending("app"),next);
  await next;
  finish();
  await old;
  assert.deepEqual(events,["old started","new applied","new finished"]);
  assert.equal(checks.has("app"),false);
});

test("rejected and invalidated requests release their slot",async()=>{
  const checks=new SourceChecks();let finishes=0;
  await assert.rejects(checks.run("a","v",{current:()=>true,execute:async()=>{throw Error("failed");},finish:()=>finishes++}),/failed/);
  assert.equal(checks.has("a"),false);
  await checks.run("a","v",{current:()=>false,execute:async()=>assert.fail("stale"),finish:()=>finishes++});
  assert.equal(finishes,2);
});


test("post-mutation read-back never joins an earlier equal-signature observation",async()=>{
  const checks=new SourceChecks();const events:string[]=[];
  let release!:()=>void;
  const hold=new Promise<void>(resolve=>{release=resolve;});
  const old=checks.run("app","same",{current:()=>true,execute:async current=>{events.push("old started");await hold;if(current())events.push("stale applied");},finish:()=>events.push("old finished")});
  await Promise.resolve();
  const fresh=checks.run("app","same",{fresh:true,current:()=>true,execute:async current=>{assert.equal(current(),true);events.push("read back");},finish:()=>events.push("fresh finished")});
  assert.notEqual(fresh,old);
  await fresh;
  release();await old;
  assert.deepEqual(events,["old started","read back","fresh finished"]);
  assert.equal(checks.has("app"),false);
});

test("an invalidated equal-signature query cannot swallow a new request",async()=>{
  const checks=new SourceChecks();let oldActive=true,applied=0;
  let release!:()=>void;
  const hold=new Promise<void>(resolve=>{release=resolve;});
  const old=checks.run("app","same",{current:()=>oldActive,execute:async current=>{await hold;if(current())applied+=100;}});
  await Promise.resolve();oldActive=false;
  const next=checks.run("app","same",{current:()=>true,execute:async()=>{applied++;}});
  assert.notEqual(next,old);await next;release();await old;
  assert.equal(applied,1);
});
