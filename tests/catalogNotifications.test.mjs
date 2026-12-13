import test from "node:test";
import assert from "node:assert/strict";
import {catalogNotificationClaim,deliverCatalogNotification} from "../src/lib/catalogNotifications.ts";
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

test("notification delivery failure is reported without exposing private error details",async()=>{
 let count=0;
 await deliverCatalogNotification({count:2},async n=>{count=n;});assert.equal(count,2);
 await assert.rejects(deliverCatalogNotification({count:1},async()=>{throw Error("https://private.example/token=secret");}),error=>error.message==="Catalog refreshed, but notification delivery failed. Review new entries in Catalogs.");
});

import {parseNotificationIntent,nextNotificationIntent} from "../src/lib/catalogNotifications.ts";
test("permission-denied pending intent survives normalization and uncertain dispatch is never retried",()=>{
 const claim={revision:"a".repeat(64),count:2};
 const pending=nextNotificationIntent(undefined,claim);
 assert.deepEqual(parseNotificationIntent(JSON.parse(JSON.stringify(pending))),{...claim,state:"pending"});
 assert.deepEqual(nextNotificationIntent(pending,undefined),pending);
 const uncertain={...claim,state:"uncertain"};
 assert.deepEqual(nextNotificationIntent(uncertain,claim),uncertain);
 assert.deepEqual(nextNotificationIntent(uncertain,{revision:"b".repeat(64),count:3}),uncertain);
 assert.equal(parseNotificationIntent({...claim,count:0,state:"pending"}),undefined);
});
