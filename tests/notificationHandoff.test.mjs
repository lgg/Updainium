import test from "node:test";
import assert from "node:assert/strict";
import {handoffNotification} from "../src/lib/catalogNotifications.ts";
import {claimUpdateNotifications,acknowledgeUpdateNotifications,updateNotificationIntent} from "../src/lib/scheduleRecords.ts";
const source={id:"app-1",url:"https://github.com/example/app",version:"2.0.0",releaseTag:"v2.0.0",releaseCheckSucceeded:true};
test("uncertain update claim survives restart and is never replayed",()=>{
  const first=claimUpdateNotifications({},[source],[source],()=>true);
  assert.equal(first.claimed.length,1);
  const persisted=JSON.parse(JSON.stringify(first.checks));
  assert.equal(updateNotificationIntent(persisted,source.id),"v2.0.0");
  assert.equal(claimUpdateNotifications(persisted,[source],[source],()=>true).claimed.length,0);
  const next=acknowledgeUpdateNotifications(persisted,[source],[{id:source.id,identity:"v2.0.0"}]);
  assert.equal(updateNotificationIntent(next,source.id),undefined);
  assert.equal(claimUpdateNotifications(next,[source],[source],()=>true).claimed.length,0);
  const newer={...source,version:"2.1.0",releaseTag:"v2.1.0"};
  assert.equal(claimUpdateNotifications(next,[newer],[newer],()=>true).claimed.length,1);
});
test("disabled, stale or already notified offers are not claimed",()=>{
  assert.equal(claimUpdateNotifications({},[source],[source],()=>false).claimed.length,0);
  assert.equal(claimUpdateNotifications({},[{...source,version:"3",releaseTag:"v3"}],[source],()=>true).claimed.length,0);
  assert.equal(claimUpdateNotifications({notified:{"app-1":"v2.0.0"}},[source],[source],()=>true).claimed.length,0);
  assert.equal(claimUpdateNotifications({},[],[source],()=>true).claimed.length,0);
});
test("shared handoff never sends after failed commit or acknowledges failed dispatch",async()=>{
  let sends=0,acks=0;
  await assert.rejects(handoffNotification(async()=>{throw Error("commit failed");},async()=>{sends++;},async()=>{acks++;}));
  assert.equal(sends,0);assert.equal(acks,0);
  await assert.rejects(handoffNotification(async()=>"claim",async()=>{sends++;throw Error("OS uncertain");},async()=>{acks++;}));
  assert.equal(sends,1);assert.equal(acks,0);
  await assert.rejects(handoffNotification(async()=>"claim",async()=>{sends++;return "sent";},async()=>{acks++;throw Error("ack failed");}));
  assert.equal(sends,2);assert.equal(acks,1);
});

test("legacy native notification migrates without replay, later exact revision remains eligible",()=>{
  const native={...source,releaseTag:undefined,packageIdentity:{manager:"snap",id:"example",source:"snap",scope:"system"},nativeInstalledRevision:"10",nativeTargetRevision:"11"};
  const legacy={notified:{"app-1":"2.0.0"}};
  const migrated=claimUpdateNotifications(legacy,[native],[native],()=>true);
  assert.equal(migrated.claimed.length,0);
  assert.equal(migrated.checks.notified["app-1"],JSON.stringify(["2.0.0","11"]));
  const later={...native,nativeTargetRevision:"12"};
  assert.equal(claimUpdateNotifications(migrated.checks,[later],[later],()=>true).claimed.length,1);
});
