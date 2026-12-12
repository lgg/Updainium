import {test} from "node:test";
import assert from "node:assert/strict";
import {NativeInventoryBatch} from "../src/lib/nativeInventoryBatch.ts";
test("one inventory request per manager and kind throughout a bounded sweep",async()=>{
  const batch=new NativeInventoryBatch<number>();let calls=0;
  const read=(kind:"installed"|"updates")=>batch.read("winget",kind,async()=>++calls);
  await batch.withBatch(async()=>{
    assert.deepEqual(await Promise.all([read("installed"),read("installed")]),[1,1]);
    assert.equal(await read("installed"),1);
    assert.equal(await read("updates"),2);
    assert.equal(await read("updates"),2);
  });
  assert.equal(await read("installed"),3);
  assert.equal(await read("installed"),4);
});
test("failed requests are not repeated within the sweep; later sweeps retry",async()=>{
  const batch=new NativeInventoryBatch<number>();let calls=0;
  const read=()=>batch.read("apt","installed",async()=>{calls++;throw Error("offline");});
  await batch.withBatch(async()=>{await assert.rejects(read(),/offline/);await assert.rejects(read(),/offline/);assert.equal(calls,1);});
  await assert.rejects(read(),/offline/);assert.equal(calls,2);
});
test("invalidation after mutation discards both snapshots without poisoning a newer request",async()=>{
  const batch=new NativeInventoryBatch<number>();let calls=0;
  await batch.withBatch(async()=>{
    const read=()=>batch.read("flatpak","installed",async()=>++calls);
    const old=read();batch.invalidate("flatpak");
    const fresh=read();
    assert.equal(await old,1);assert.equal(await fresh,2);assert.equal(await read(),2);
  });
});
