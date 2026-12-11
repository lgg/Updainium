import test from "node:test";
import assert from "node:assert/strict";
import {
  availableUpdateSignature,
  appUpdatePreference,
  patchAppUpdatePreference,
  scheduledSourceDue,
  isUpdateCheckDue,
  normalizeUpdateCheckInterval,
  mergeScheduleRecords,
  freshScheduledObservation,
} from "../src/lib/updateSchedule.ts";

const HOUR = 60 * 60 * 1000;
const DAY = 24 * HOUR;

test("unknown or missing intervals fall back to disabled", () => {
  assert.equal(normalizeUpdateCheckInterval(undefined), "disabled");
  assert.equal(normalizeUpdateCheckInterval("yearly"), "disabled");
  assert.equal(normalizeUpdateCheckInterval("weekly"), "weekly");
});

test("disabled interval is never due", () => {
  assert.equal(isUpdateCheckDue("disabled", undefined, Date.now()), false);
});

test("an interval is due immediately when it has never run", () => {
  assert.equal(isUpdateCheckDue("daily", undefined, Date.now()), true);
});

test("an interval becomes due once its period has elapsed", () => {
  const now = 10 * DAY;
  assert.equal(isUpdateCheckDue("daily", now - DAY + 1, now), false);
  assert.equal(isUpdateCheckDue("daily", now - DAY, now), true);
  assert.equal(isUpdateCheckDue("hourly", now - HOUR, now), true);
});

test("update signature is stable regardless of order", () => {
  const a = { id: "a", version: "1.0.0" };
  const b = { id: "b", version: "2.0.0" };
  assert.equal(availableUpdateSignature([a, b]), availableUpdateSignature([b, a]));
  assert.equal(availableUpdateSignature([]), "");
});

test("update signature changes when a version changes", () => {
  const before = availableUpdateSignature([{ id: "a", version: "1.0.0" }]);
  const after = availableUpdateSignature([{ id: "a", version: "1.0.1" }]);
  assert.notEqual(before, after);
});

test("a backward clock change cannot postpone checks indefinitely",()=>{
  assert.equal(isUpdateCheckDue("daily",2*DAY,DAY),true);
  assert.equal(isUpdateCheckDue("disabled",2*DAY,DAY),false);
});

test("per-app preference updates preserve other apps and global options",()=>{
  const initial={interval:"daily",notifications:true,apps:{a:{interval:"weekly",notify:true},b:{prefetch:false}}};
  const changed=patchAppUpdatePreference(initial,"a",{notify:false});
  assert.equal(changed.interval,"daily");assert.equal(changed.notifications,true);
  assert.deepEqual(changed.apps.b,{prefetch:false});
  assert.equal(changed.apps.a.interval,"weekly");assert.equal(changed.apps.a.notify,false);
  assert.equal(initial.apps.a.notify,true);
  const inherited=patchAppUpdatePreference(changed,"a",{interval:undefined});
  assert.equal(inherited.apps.a.interval,undefined);
});
test("unattempted and invalid timestamps are due immediately",()=>{
  for(const timestamp of [0,-1,NaN,Infinity,undefined])assert.equal(scheduledSourceDue({},{},"daily",timestamp,100),true);
});


test("scheduled metadata merges against current binding without reviving removed sources",()=>{
  const a={id:"a",url:"https://github.com/a/a",version:"v9",releaseCheckSucceeded:true},b={id:"b",url:"https://github.com/b/b",version:"v2",releaseCheckSucceeded:true};
  const rebound={...a,url:"https://github.com/a/new"};
  const input={interval:"daily",attempts:{a:500,b:200,removed:100},notified:{b:"v1"}};
  const attempts=mergeScheduleRecords(input,[rebound,b],"attempts",[
    {source:a,value:900},{source:b,value:100},{source:{id:"removed",url:"https://github.com/r/r"},value:999}
  ]);
  assert.deepEqual(attempts.attempts,{a:500,b:200});
  assert.equal(attempts.interval,"daily");assert.deepEqual(attempts.notified,{b:"v1"});
  assert.deepEqual(mergeScheduleRecords(attempts,[rebound,b],"attempts",[{source:rebound,value:800}]).attempts,{a:800,b:200});
  assert.deepEqual(mergeScheduleRecords(attempts,[rebound,b],"notified",[{source:a,value:"v9"},{source:b,value:"v2"}]).notified,{b:"v2"});
  assert.equal(input.attempts.removed,100);
});


test("a clock rollback replaces a future attempt with the newly observed timestamp",()=>{
  const source={id:"app",url:"https://github.com/a/b"};
  const result=mergeScheduleRecords({attempts:{app:2000}},[source],"attempts",[{source,value:1000}],1000);
  assert.deepEqual(result.attempts,{app:1000});
  assert.equal(isUpdateCheckDue("daily",result.attempts.app,1001),false);
});

test("scheduled effects require a successful observation made for this exact attempt and binding",()=>{
  const target={id:"app",url:"https://github.com/a/b",assetExtension:".zip"};
  const observed={...target,checkedAt:new Date(2000).toISOString(),releaseCheckSucceeded:true};
  assert.equal(freshScheduledObservation(target,observed,1000,3000),true);
  for(const stale of [undefined,{...observed,id:"other"},{...observed,url:"https://github.com/a/c"},{...observed,assetExtension:".exe"},{...observed,releaseCheckSucceeded:false},{...observed,checkedAt:new Date(999).toISOString()},{...observed,checkedAt:"invalid"},{...observed,checkedAt:new Date(3001).toISOString()}]){
    assert.equal(freshScheduledObservation(target,stale,1000,3000),false);
  }
  assert.equal(freshScheduledObservation(target,observed,undefined,3000),false);
});

test("invalid timestamps and disabled or ignored schedules cannot authorize background checks",()=>{
 assert.equal(isUpdateCheckDue("unknown",undefined,1000),false);
 assert.equal(isUpdateCheckDue("daily",undefined,NaN),false);
 assert.equal(scheduledSourceDue({ignoreIndefinitely:true},{},"daily",undefined,1000),false);
 assert.equal(scheduledSourceDue({ignoredUntil:"invalid"},{},"daily",undefined,1000),false);
 assert.equal(scheduledSourceDue({ignoredUntil:"1970-01-01T00:00:00Z"},{},"daily",undefined,1000),true);
});
test("notification signatures preserve exact tags and cannot collide through delimiters",()=>{
 assert.notEqual(availableUpdateSignature([{id:"a",version:"display",releaseTag:"v1"}]),availableUpdateSignature([{id:"a",version:"display",releaseTag:"v2"}]));
 assert.notEqual(availableUpdateSignature([{id:"a",version:"v1|b@v2"}]),availableUpdateSignature([{id:"a",version:"v1"},{id:"b",version:"v2"}]));
});

test("malformed explicit app overrides never inherit enabled background behavior",()=>{
 assert.deepEqual(appUpdatePreference("invalid"),{interval:"disabled",notify:false,prefetch:false});
 assert.deepEqual(appUpdatePreference({interval:"unknown",notify:"true",prefetch:1}),{interval:"disabled",notify:false,prefetch:false});
 assert.equal(appUpdatePreference({notify:false}).notify,false);
 assert.equal(appUpdatePreference({}).prefetch,undefined);
 assert.throws(()=>patchAppUpdatePreference({},"constructor",{notify:true}));
 assert.throws(()=>patchAppUpdatePreference({},"app",{prefetch:"true"}));
});
