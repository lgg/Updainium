import {test} from "node:test";
import assert from "node:assert/strict";
import {backupReplacementRemovals,backupReviewMatches,captureBackupRestoreChoices} from "../src/lib/backupRestoreReview.ts";

test("restore review cannot survive another backup, review, or committed settings object",()=>{
  const backup={sources:[]},settings={sources:[]};
  assert.equal(backupReviewMatches(backup,settings,backup,settings,settings),true);
  assert.equal(backupReviewMatches(backup,settings,{...backup},settings,settings),false);
  assert.equal(backupReviewMatches(backup,settings,backup,{...settings},settings),false);
  assert.equal(backupReviewMatches(backup,settings,backup,settings,{...settings}),false);
  assert.equal(backupReviewMatches(backup,settings,null,settings,settings),false);
});
test("schedule is not authorized by a previously checked disabled preference",()=>{
  assert.deepEqual(captureBackupRestoreChoices("replace",false,true,true),{mode:"replace",preferences:false,schedule:false,appearance:true});
  const reviewed=captureBackupRestoreChoices("merge",true,true,false);
  assert.equal(reviewed.schedule,true);
  assert.equal(Object.isFrozen(reviewed),true);
});
test("replacement lists exactly the local rows without a canonical matching source",()=>{
  const key=(value:string)=>new URL(value).href.replace(/\/$/,"").toLowerCase();
  const local=[{id:"keep",url:"https://github.com/OWNER/APP/"},{id:"remove",url:"https://github.com/other/app"},{id:"legacy",url:"invalid"}];
  const incoming=[{url:"https://github.com/owner/app"}];
  assert.deepEqual(backupReplacementRemovals(local,incoming,key).map(row=>row.id),["remove","legacy"]);
  assert.deepEqual(backupReplacementRemovals(local,[],key),local);
});
