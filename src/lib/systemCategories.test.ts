import {test} from "node:test";
import assert from "node:assert/strict";
import {configuredGroups,systemCategories,validSystemCategory} from "./systemCategories.ts";
test("catalog routes do not infer installation ownership from a name or repository",()=>{
  assert.deepEqual(configuredGroups({}),["unclassified","origin:unknown"]);
  assert.deepEqual(configuredGroups({trackingOnly:true}),["tracking-only","origin:unknown"]);
  assert.deepEqual(configuredGroups({portableDirectory:"/local/app"}),["managed-portable","origin:unknown"]);
  assert.deepEqual(configuredGroups({packageIdentity:{manager:"winget",source:"winget"}}),["package-managers","manager:winget","origin:unknown"]);
  assert.deepEqual(configuredGroups({packageIdentity:{manager:"msstore",source:"msstore"}}),["stores","manager:msstore","origin:unknown"]);
  assert.deepEqual(configuredGroups({packageIdentity:{manager:"unknown",source:"unknown"}}),["unclassified","origin:unknown"]);
  assert.deepEqual(configuredGroups({trackingOnly:true,portableDirectory:"/local"}),["unclassified","origin:unknown"]);
});
test("stable group IDs, overlapping aggregates and manager counts",()=>{
  const counts=Object.fromEntries(systemCategories([{}, {packageIdentity:{manager:"msstore",source:"msstore"}},{packageIdentity:{manager:"scoop",source:"main"}},{packageIdentity:{manager:"scoop",source:"extras"}}]).map(row=>[row.id,row.count]));
  assert.equal(counts.unclassified,1);assert.equal(counts.stores,1);assert.equal(counts["manager:msstore"],1);
  assert.equal(counts["package-managers"],2);assert.equal(counts["manager:scoop"],2);
  assert.equal(counts["manager:apt"],0);
  assert.equal(validSystemCategory("manager:steam"),false);assert.equal(validSystemCategory("manager:apt"),true);assert.equal(validSystemCategory(""),true);
});

test("assigned origin groups and authority are independent of configured route",()=>{const groups=configuredGroups({packageIdentity:{manager:"winget",source:"winget"},installationOrigin:"heroic",updateAuthority:"vendor"});assert.deepEqual(groups,["package-managers","manager:winget","origin:heroic","origin-group:games-launchers","authority:vendor"]);assert.equal(validSystemCategory("origin-group:games-launchers"),true);});
