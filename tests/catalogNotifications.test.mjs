import test from "node:test";
import assert from "node:assert/strict";
import {catalogNotificationClaim} from "../src/lib/catalogNotifications.ts";
const base={enabled:true,fresh:true,added:["app/win","app/linux"],catalog:{id:"feed",version:1}};
test("notification is opt-in, fresh and requires actual additions",async()=>{
 for(const patch of [{enabled:false},{fresh:false},{added:[]}])assert.equal(await catalogNotificationClaim({...base,...patch}),undefined);
});
test("revision claims deduplicate repeated and reordered additions",async()=>{
 const first=await catalogNotificationClaim(base);
 assert.equal(first.count,2);assert.match(first.revision,/^[a-f0-9]{64}$/);
 assert.equal(await catalogNotificationClaim({...base,added:["app/linux","app/win","app/win"],previous:first.revision}),undefined);
 const changed=await catalogNotificationClaim({...base,catalog:{id:"feed",version:2},previous:first.revision});
 assert.notEqual(changed.revision,first.revision);
});
test("oversized or malformed identities never create a notification claim",async()=>{
 assert.equal(await catalogNotificationClaim({...base,added:["x".repeat(162)]}),undefined);
 assert.equal(await catalogNotificationClaim({...base,catalog:"x".repeat(1024*1024)}),undefined);
});
