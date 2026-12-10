import test from "node:test";
import assert from "node:assert/strict";
import {mergeScheduleRecords,freshScheduledObservation,sameNotificationOffer} from "../src/lib/scheduleRecords.ts";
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
