import test from "node:test";
import assert from "node:assert/strict";
import {createGuiShutdown} from "../src/lib/guiShutdown.ts";
test("draft refuses shutdown without flushing and stale requests cannot clear ownership",async()=>{
  const gui=createGuiShutdown();
  gui.register({check:()=>"draft"});
  assert.equal(gui.begin("1"),true);
  assert.equal(gui.begin("2"),false);
  gui.finish("2");assert.equal(gui.pending(),true);
  assert.equal(await gui.prepare("1",async()=>assert.fail("draft flush")),"draft");
  gui.finish("1");assert.equal(gui.pending(),false);
});
test("waits for busy operation and drains participants before global writes",async()=>{
  const gui=createGuiShutdown();let now=0,busy=true;const calls=[];
  gui.register({check:()=>busy?"busy":undefined,flush:async()=>{calls.push("view");}});
  gui.begin("1");
  const result=await gui.prepare("1",async()=>{calls.push("settings");},()=>now,async ms=>{now+=ms;busy=false;});
  assert.equal(result,undefined);assert.deepEqual(calls,["view","settings"]);
});
test("failed flush is a settings veto",async()=>{
  const gui=createGuiShutdown();gui.begin("1");
  gui.register({check:()=>undefined,flush:async()=>{throw Error("disk");}});
  assert.equal(await gui.prepare("1",async()=>assert.fail("global flush")),"settings");
});
test("a participant registered while draining is also checked",async()=>{
  const gui=createGuiShutdown();gui.begin("1");let changed=false,now=0;
  gui.register({check:()=>undefined});
  const result=await gui.prepare("1",async()=>{if(!changed){changed=true;gui.register({check:()=>"draft"});}},()=>now,async ms=>{now+=ms;});
  assert.equal(result,"draft");
});
test("busy operation times out without forcing exit",async()=>{
  const gui=createGuiShutdown();gui.begin("1");let now=0;
  gui.register({check:()=>"busy"});
  assert.equal(await gui.prepare("1",async()=>assert.fail("busy flush"),()=>now,async ms=>{now+=ms;}),"timeout");
});
test("a superseded request cannot authorize exit after a late flush",async()=>{
  const gui=createGuiShutdown();gui.begin("1");
  assert.equal(await gui.prepare("1",async()=>{gui.finish("1");gui.begin("2");}),"timeout");
  assert.equal(gui.pending(),true);
});
