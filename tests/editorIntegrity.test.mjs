import test from "node:test";
import assert from "node:assert/strict";
import {editorReviewKey,reviewIsCurrent,editedIgnoreDeadline} from "../src/lib/editorIntegrity.ts";
test("review is tied to editor instance even if a reopened form contains identical values",()=>{
 const a=editorReviewKey(1,["repo","path",false]), b=editorReviewKey(2,["repo","path",false]);
 assert.equal(reviewIsCurrent(a,b,true,false),false);
 assert.equal(reviewIsCurrent(a,a,false,false),false);
 assert.equal(reviewIsCurrent(a,a,true,true),false);
 assert.equal(reviewIsCurrent(a,a,true,false),true);
 assert.equal(reviewIsCurrent(a,editorReviewKey(1,["repo","other",false]),true,false),false);
});
test("editing unrelated settings does not extend an existing ignore deadline",()=>{
 const old="2026-12-13T04:30:00.000Z",now=Date.parse("2026-12-12T10:00:00Z");
 assert.equal(editedIgnoreDeadline(old,"1","1",false,now),old);
 assert.equal(editedIgnoreDeadline(old,"1","2",false,now),"2026-12-14T10:00:00.000Z");
 assert.equal(editedIgnoreDeadline(old,"1","",false,now),undefined);
 assert.equal(editedIgnoreDeadline(old,"1","1",true,now),undefined);
 assert.throws(()=>editedIgnoreDeadline(old,"1","1e100",false,now));
});

import {editorCapabilities} from "../src/lib/editorIntegrity.ts";
test("editor mode capabilities exclude inactive execution configuration",()=>{
 for(const os of ["windows","macos","linux",undefined]){
  const tracking=editorCapabilities("tracking",os);
  assert.equal(tracking.supported,true);assert.equal(tracking.identify,false);
  assert.equal(tracking.installerDirectory,false);assert.equal(tracking.launchArguments,false);assert.equal(tracking.launchEnvironment,false);
 }
 assert.equal(editorCapabilities("link","windows").identifierRequired,true);
 assert.equal(editorCapabilities("installer","windows").installerDirectory,true);
 assert.equal(editorCapabilities("managed","windows").installerDirectory,false);
 assert.equal(editorCapabilities("managed","macos").launchEnvironment,false);
 assert.equal(editorCapabilities("managed","linux").launchEnvironment,true);
 assert.equal(editorCapabilities("installer",undefined).supported,false);
});
