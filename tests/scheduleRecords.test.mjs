import test from "node:test";
import assert from "node:assert/strict";
import {mergeScheduleRecords,freshScheduledObservation,freshScheduledComparison,sameNotificationOffer} from "../src/lib/scheduleRecords.ts";
const offer={id:"app",url:"https://github.com/a/b",version:"v2",releaseTag:"v2",assetUrl:"https://example.com/v2.zip",assetName:"v2.zip",sha256:"a".repeat(64),checkedAt:new Date(2000).toISOString(),releaseCheckSucceeded:true};
test("a delivered notification is recorded only for the same current offer",()=>{
 const old={notified:{app:"v1",other:"v3"}};
 assert.deepEqual(mergeScheduleRecords(old,[offer],"notified",[{source:offer,value:"v2"}]).notified,{app:"v2"});
 for(const row of [{...offer,version:"v3",releaseTag:"v3"},{...offer,assetUrl:"https://other.example/a.zip"},{...offer,releaseCheckSucceeded:false},{...offer,skippedVersions:["v2"]},{...offer,ignoreIndefinitely:true},{...offer,url:"https://github.com/a/c"}]){
  assert.equal(sameNotificationOffer(offer,row),false);
  assert.deepEqual(mergeScheduleRecords(old,[row],"notified",[{source:offer,value:"v2"}]).notified,{app:"v1"});
 }
 assert.deepEqual(mergeScheduleRecords(old,[offer],"notified",[{source:offer,value:"v9"}]).notified,{app:"v1"});
 assert.equal(sameNotificationOffer(offer,{...offer,downloadPath:"/cache/v2.zip"}),true);
});
test("duplicate source IDs cannot receive either scheduled record",()=>{
 for(const key of ["attempts","notified"]){
  const value=key==="attempts"?2000:"v2";
  assert.deepEqual(mergeScheduleRecords({[key]:{app:value}},[offer,{...offer,url:"https://github.com/a/c"}],key,[{source:offer,value}])[key],{});
 }
});
test("fresh observation requires exact binding and attempt time",()=>{
 assert.equal(freshScheduledObservation(offer,offer,1000,3000),true);
 assert.equal(freshScheduledObservation(offer,offer,2001,3000),false);
 assert.equal(freshScheduledObservation(offer,{...offer,portableDirectory:"/apps/a"},1000,3000),false);
 assert.equal(freshScheduledObservation(offer,offer,1000,1999),false);
});
test("attempt records keep newer observations and replace future timestamps after a clock rollback",()=>{
 assert.deepEqual(mergeScheduleRecords({attempts:{app:2000}},[offer],"attempts",[{source:offer,value:1000}],3000).attempts,{app:2000});
 assert.deepEqual(mergeScheduleRecords({attempts:{app:2000}},[offer],"attempts",[{source:offer,value:1000}],1000).attempts,{app:1000});
});
test("scheduled comparisons require fresh installation evidence or an unchanged manual declaration",()=>{
 const check=(row,installedAt,state,target=offer)=>freshScheduledComparison(target,row,1000,installedAt,state,3000);
 assert.equal(check(offer,1500,"up-to-date"),true);
 assert.equal(check(offer,1500,"not-installed"),true);
 assert.equal(check(offer,999,"update-available"),false);
 assert.equal(check(offer,3001,"up-to-date"),false);
 assert.equal(check(offer,undefined,"up-to-date"),false);
 assert.equal(check(offer,1500,"unknown"),false);
 assert.equal(check({...offer,releaseCheckSucceeded:false},1500,"up-to-date"),false);
 const manual={...offer,installedVersionSource:"manual",lastKnownInstalledVersion:"v1"};
 assert.equal(check(manual,undefined,"update-available",manual),true);
 assert.equal(check({...manual,lastKnownInstalledVersion:"v2"},undefined,"up-to-date",manual),false);
 assert.equal(check(manual,undefined,"not-installed",manual),false);
 const managed={...manual,portableDirectory:"/apps/a"};
 assert.equal(check(managed,undefined,"update-available",managed),false);
});

test("normalization or prerelease evidence changing during a notification invalidates the offer",()=>{
 for(const changed of [{...offer,normalizedVersion:"2.1"},{...offer,releasePrerelease:true}]){
   assert.equal(sameNotificationOffer(offer,changed),false);
   assert.deepEqual(mergeScheduleRecords({notified:{app:"v1"}},[changed],"notified",[{source:offer,value:"v2"}]).notified,{app:"v1"});
 }
});

test("invalid clock, comparison state and notification identity cannot persist scheduled evidence",()=>{
 for(const now of [NaN,Infinity,-1,1.5,8640000000000001]){
  assert.equal(freshScheduledObservation(offer,offer,1000,now),false);
  assert.deepEqual(mergeScheduleRecords({},[offer],"attempts",[{source:offer,value:1000}],now).attempts,{});
 }
 assert.deepEqual(mergeScheduleRecords({},[offer],"attempts",[{source:offer,value:2000}],1000).attempts,{});
 assert.equal(freshScheduledComparison(offer,offer,1000,1500,"invented",3000),false);
 for(const tag of ["","v2\u0085","v2\ud800","é".repeat(513)]){
  const row={...offer,releaseTag:tag};
  assert.deepEqual(mergeScheduleRecords({},[row],"notified",[{source:row,value:tag}],3000).notified,{});
 }
});

import {notificationOfferIdentity} from "../src/lib/scheduleRecords.ts";
test("a native update with unchanged displayed version has a distinct revision identity",()=>{
 const first={...offer,packageIdentity:{manager:"flatpak",name:"org.example.App"},nativeTargetRevision:"a".repeat(64)};
 const second={...first,nativeTargetRevision:"b".repeat(64)};
 const value=notificationOfferIdentity(first);
 assert.ok(value);assert.notEqual(value,notificationOfferIdentity(second));
 assert.equal(sameNotificationOffer(first,second),false);
 assert.deepEqual(mergeScheduleRecords({},[first],"notified",[{source:first,value}]).notified,{app:value});
 assert.deepEqual(mergeScheduleRecords({},[second],"notified",[{source:first,value}]).notified,{});
 assert.equal(notificationOfferIdentity({...first,nativeTargetRevision:"bad"}),undefined);
});
