import {test} from "node:test";
import assert from "node:assert/strict";
import {configuredGroups,systemCategories,validSystemCategory,localObservationGroups} from "./systemCategories.ts";
import {reconcileInventory} from "./inventoryReconciliation.ts";
test("catalog routes do not infer installation ownership from a name or repository",()=>{
  assert.deepEqual(configuredGroups({}),["unclassified","origin:unknown","authority:unknown"]);
  assert.deepEqual(configuredGroups({trackingOnly:true}),["tracking-only","origin:unknown","authority:unknown"]);
  assert.deepEqual(configuredGroups({portableDirectory:"/local/app"}),["managed-portable","origin:unknown","authority:unknown"]);
  assert.deepEqual(configuredGroups({packageIdentity:{manager:"winget",source:"winget"}}),["package-managers","manager:winget","origin:unknown","authority:unknown"]);
  assert.deepEqual(configuredGroups({packageIdentity:{manager:"msstore",source:"msstore"}}),["stores","manager:msstore","origin:unknown","authority:unknown"]);
  assert.deepEqual(configuredGroups({packageIdentity:{manager:"unknown",source:"unknown"}}),["unclassified","origin:unknown","authority:unknown"]);
  assert.deepEqual(configuredGroups({trackingOnly:true,portableDirectory:"/local"}),["unclassified","origin:unknown","authority:unknown"]);
});
test("stable group IDs, overlapping aggregates and manager counts",()=>{
  const counts=Object.fromEntries(systemCategories([{}, {packageIdentity:{manager:"msstore",source:"msstore"}},{packageIdentity:{manager:"scoop",source:"main"}},{packageIdentity:{manager:"scoop",source:"extras"}}]).map(row=>[row.id,row.count]));
  assert.equal(counts.unclassified,1);assert.equal(counts.stores,1);assert.equal(counts["manager:msstore"],1);
  assert.equal(counts["package-managers"],2);assert.equal(counts["manager:scoop"],2);
  assert.equal(counts["manager:apt"],0);
  assert.equal(validSystemCategory("manager:steam"),false);assert.equal(validSystemCategory("manager:apt"),true);assert.equal(validSystemCategory(""),true);
});

test("assigned origin groups and authority are independent of configured route",()=>{const groups=configuredGroups({packageIdentity:{manager:"winget",source:"winget"},installationOrigin:"heroic",updateAuthority:"vendor"});assert.deepEqual(groups,["package-managers","manager:winget","origin:heroic","origin-group:games-launchers","authority:vendor"]);assert.equal(validSystemCategory("origin-group:games-launchers"),true);});

test("unset, invalid and explicitly unknown update authority share the review filter",()=>{
  const rows=[{}, {updateAuthority:"unknown" as const},{updateAuthority:"vendor" as const},{updateAuthority:"invalid" as unknown as "unknown"}];
  const counts=Object.fromEntries(systemCategories(rows).map(row=>[row.id,row.count]));
  assert.equal(counts["authority:unknown"],3);
  assert.equal(counts["authority:vendor"],1);
  assert.equal(validSystemCategory("authority:unknown"),true);
  assert.equal(configuredGroups({updateAuthority:"vendor"}).includes("authority:unknown"),false);
});

test("malformed route evidence is unclassified rather than presented as managed",()=>{
  const rows:unknown[]=[{portableDirectory:" "},{portableDirectory:false},{trackingOnly:"true"},{packageIdentity:[]},{packageIdentity:{manager:"winget",source:"winget"},portableDirectory:"/apps"},{trackingOnly:true,packageIdentity:{manager:"winget",source:"winget"}}];
  for(const row of rows)assert.deepEqual(configuredGroups(row as Parameters<typeof configuredGroups>[0]),["unclassified","origin:unknown","authority:unknown"]);
});

test("local observations use provenance groups without being counted as tracked managed applications",()=>{
  const local={id:"local-00000000-0000-4000-8000-000000000001",adapter:"heroic-epic",nativeId:"game",scope:"library",name:"Game",observedAt:100,authorityOverride:"vendor"} as const;
  assert.deepEqual(localObservationGroups(local),["local-observations","origin:heroic","origin-group:games-launchers","authority:vendor"]);
  const counts=Object.fromEntries(systemCategories([{installationOrigin:"heroic",updateAuthority:"vendor"}],[local]).map(row=>[row.id,row]));
  assert.equal(counts["origin:heroic"].count,1);assert.equal(counts["origin:heroic"].observationCount,1);
  assert.equal(counts["managed-portable"].observationCount,0);assert.equal(counts["manager:winget"].observationCount,0);
  assert.equal(counts["local-observations"].count,0);assert.equal(counts["local-observations"].observationCount,1);
  assert.equal(validSystemCategory("local-observations"),true);
  assert.equal(configuredGroups({}).includes("local-observations"),false);
});

test("exact observation groups count once in aggregates while stale and conflicting evidence remains visible",()=>{
 const now=1000000000;
 const base={id:"a",adapter:"epic",nativeId:"GameA",scope:"library",name:"Game",path:"D:/Games/Game",observedAt:now,authorityOverride:"vendor"} as const;
 const other={...base,id:"b",adapter:"heroic-epic" as const,observedAt:now-7*86400000};
 const third={...base,id:"c",scope:"system"};
 const groups=Object.fromEntries(systemCategories([], [base,other,third],reconcileInventory([base,other,third],now).byId).map(row=>[row.id,row]));
 assert.equal(groups["origin-group:games-launchers"].observationCount,3);
 assert.equal(groups["origin-group:games-launchers"].distinctObservationCount,2);
 assert.equal(groups["local-review"].distinctObservationCount,2);
 assert.equal(groups["local-stale"].observationCount,1);
 assert.equal(groups["local-observations"].count,0);
 assert.equal(validSystemCategory("local-review"),true);
 assert.equal(validSystemCategory("local-stale"),true);
});
