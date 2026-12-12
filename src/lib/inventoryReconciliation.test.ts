import {test} from "node:test";
import assert from "node:assert/strict";
import {reconcileInventory,exactObservationGroup,matchesOriginFilter,OBSERVATION_REVIEW_AGE_MS} from "./inventoryReconciliation.ts";
import type {LocalEntry} from "./localInventory.ts";
const now=Date.now();
const a:LocalEntry={id:"a",adapter:"epic",nativeId:"GameA",scope:"library",name:"Game",path:"D:\\Games\\Game",build:"1",observedAt:now};
test("shared store product plus exact directory groups overlapping clients without merging evidence",()=>{
  const b:LocalEntry={...a,id:"b",adapter:"heroic-epic",path:"D:/Games/Game"};
  const c:LocalEntry={...a,id:"c",adapter:"legendary",path:"D:/Games/Other"};
  const d:LocalEntry={...a,id:"d",adapter:"steam",nativeId:"42",path:"D:/Games/Game"};
  const e:LocalEntry={...a,id:"e",adapter:"heroic-epic",nativeId:"OtherGame",path:"D:/Games/Other"};
  const result=reconcileInventory([a,b,c,d,e],now);
  assert.equal(result.exactGroups,4);
  assert.equal(result.byId.get("a")?.sameInstallation,1);
  assert.equal(result.byId.get("a")?.sharedPath,1);
  assert.equal(result.byId.get("c")?.sameInstallation,0);
  assert.equal(result.byId.get("c")?.sharedPath,1);
  assert.equal(result.byId.get("b")?.needsReview,true);
  assert.notEqual(exactObservationGroup(a),exactObservationGroup({...a,path:"D:/games/Game"}));
});
test("conflicting builds, stale observations and independent user authority require review",()=>{
 const b:LocalEntry={...a,id:"b",adapter:"legendary",build:"2",observedAt:now-OBSERVATION_REVIEW_AGE_MS};
 const result=reconcileInventory([a,b],now);
 assert.equal(result.byId.get("a")?.conflictingBuild,true);assert.equal(result.byId.get("b")?.stale,true);
 const assigned:LocalEntry={...a,authorityOverride:"vendor"};
 assert.equal(reconcileInventory([assigned],now).byId.get("a")?.needsReview,false);
 assert.equal(exactObservationGroup({...a,path:"D:/../other"}),undefined);
 assert.equal(exactObservationGroup({...a,adapter:"windows-registry"}),undefined);
 assert.equal(exactObservationGroup({...a,path:"//remote/share"}),undefined);
 assert.equal(exactObservationGroup({...a,path:"D:/"}),undefined);
 assert.equal(exactObservationGroup({...a,path:"/"}),undefined);
 assert.equal(exactObservationGroup({...a,path:"D:/Games//Game"}),undefined);
 for(const path of ["D:/Games/Game:stream","D:/Games./Game","D:/Games /Game","/games/\u0085Game"])assert.equal(exactObservationGroup({...a,path}),undefined);
});
test("aggregate filters respect explicit origins without inferring an updater",()=>{
 assert.equal(matchesOriginFilter("heroic","group:games-launchers"),true);
 assert.equal(matchesOriginFilter("gog-distribution","group:games-launchers"),true);
 assert.equal(matchesOriginFilter("msstore","group:platform-stores"),true);
 assert.equal(matchesOriginFilter("winget","group:package-managers"),true);
 assert.equal(matchesOriginFilter("manual","group:games-launchers"),false);
 assert.equal(matchesOriginFilter("unknown","unknown"),true);
});

test("Riot and Battle.net observations stay distinct and read-only by default",()=>{
 const riot:LocalEntry={...a,id:"riot",adapter:"riot",nativeId:"valorant.live"};
 const wow:LocalEntry={...a,id:"wow",adapter:"battle-net",nativeId:"wow"};
 const result=reconcileInventory([riot,wow],now);
 assert.equal(result.exactGroups,2);
 assert.equal(result.byId.get("riot")?.sharedPath,1);
 assert.equal(result.byId.get("wow")?.needsReview,true);
 assert.equal(matchesOriginFilter("riot","group:games-launchers"),true);
 assert.equal(matchesOriginFilter("battle-net","group:games-launchers"),true);
});

test("a missing or invalid reconciliation clock never marks evidence fresh",()=>{
 const assigned:LocalEntry={...a,authorityOverride:"vendor"};
 for(const clock of [NaN,Infinity,-1,now-1]){
   const result=reconcileInventory([assigned],clock).byId.get(assigned.id);
   assert.equal(result?.stale,true);
   assert.equal(result?.needsReview,true);
 }
});

test("different scopes at the same directory remain separate observations",()=>{
 const other:LocalEntry={...a,id:"other",scope:"machine"};
 const result=reconcileInventory([a,other],now);
 assert.equal(result.exactGroups,2);
 assert.equal(result.byId.get("a")?.sameInstallation,0);
 assert.equal(result.byId.get("a")?.sharedPath,1);
 assert.equal(result.byId.get("other")?.needsReview,true);
});
