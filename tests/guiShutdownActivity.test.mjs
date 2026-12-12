import test from "node:test";
import assert from "node:assert/strict";
import {createGuiShutdown} from "../src/lib/guiShutdown.ts";
test("activity admitted before shutdown blocks drain until its last continuation settles",async()=>{
 const gui=createGuiShutdown();let release,now=0,flushed=false;
 const work=gui.track(()=>new Promise(resolve=>{release=resolve;}));
 assert.equal(gui.blocker(),"busy");assert.equal(gui.begin("1"),true);
 assert.equal(gui.acquire(),undefined);
 await assert.rejects(gui.track(()=>assert.fail("new operation admitted")),/shutdown/);
 const outcome=await gui.prepare("1",async()=>{flushed=true;},()=>now,async ms=>{now+=ms;release();await work;});
 assert.equal(outcome,undefined);assert.equal(flushed,true);
 gui.finish("1");assert.equal(gui.blocker(),undefined);
});
test("failed activities release ownership and double release cannot clear another operation",async()=>{
 const gui=createGuiShutdown();
 await assert.rejects(gui.track(()=>{throw Error("worker");}),/worker/);
 assert.equal(gui.blocker(),undefined);
 const a=gui.acquire(),b=gui.acquire();a();a();assert.equal(gui.blocker(),"busy");b();assert.equal(gui.blocker(),undefined);
});
test("participant exceptions veto safe shutdown rather than silently permitting exit",async()=>{
 const gui=createGuiShutdown();gui.register({check:()=>{throw Error("unavailable");}});gui.begin("1");
 assert.equal(await gui.prepare("1",async()=>assert.fail("unexpected flush")),"settings");
});
