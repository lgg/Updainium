import {test} from "node:test";
import assert from "node:assert/strict";
import {configuredGroups,systemCategories,validSystemCategory} from "./systemCategories.ts";
test("catalog routes do not infer installation ownership from a name or repository",()=>{
  assert.deepEqual(configuredGroups({}),["unclassified"]);
  assert.deepEqual(configuredGroups({trackingOnly:true}),["tracking-only"]);
  assert.deepEqual(configuredGroups({portableDirectory:"/local/app"}),["managed-portable"]);
  assert.deepEqual(configuredGroups({packageIdentity:{manager:"winget",source:"winget"}}),["package-managers","manager:winget"]);
  assert.deepEqual(configuredGroups({packageIdentity:{manager:"msstore",source:"msstore"}}),["stores","manager:msstore"]);
  assert.deepEqual(configuredGroups({packageIdentity:{manager:"unknown",source:"unknown"}}),["unclassified"]);
  assert.deepEqual(configuredGroups({trackingOnly:true,portableDirectory:"/local"}),["unclassified"]);
});
test("stable group IDs, overlapping aggregates and manager counts",()=>{
  const counts=Object.fromEntries(systemCategories([{}, {packageIdentity:{manager:"msstore",source:"msstore"}},{packageIdentity:{manager:"scoop",source:"main"}},{packageIdentity:{manager:"scoop",source:"extras"}}]).map(row=>[row.id,row.count]));
  assert.equal(counts.unclassified,1);assert.equal(counts.stores,1);assert.equal(counts["manager:msstore"],1);
  assert.equal(counts["package-managers"],2);assert.equal(counts["manager:scoop"],2);
  assert.equal(counts["manager:apt"],0);
  assert.equal(validSystemCategory("manager:steam"),false);assert.equal(validSystemCategory("manager:apt"),true);assert.equal(validSystemCategory(""),true);
});
