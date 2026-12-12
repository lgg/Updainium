import {test} from "node:test";
import assert from "node:assert/strict";
import {managedObservationComplete,managedReadbackMatches} from "../src/lib/managedObservation.ts";

test("managed observation distinguishes repairable damage, absence and healthy installation",()=>{
  const healthy={version:"v2",executable:"/apps/app"};
  assert.equal(managedObservationComplete(healthy),true);
  assert.equal(managedReadbackMatches(healthy,"v2","v2"),true);
  for(const state of [undefined,{version:"v2",executable:null},{version:null,executable:"/apps/app"},{version:"",executable:"/apps/app"},{version:"v2",executable:" "}])assert.equal(managedObservationComplete(state),false);
  assert.equal(managedReadbackMatches({version:"v2",executable:null},"v2","v2"),false);
  assert.equal(managedReadbackMatches(healthy,"v1","v2"),false);
  assert.equal(managedReadbackMatches(healthy,"v2","2"),false);
  assert.equal(managedReadbackMatches({version:null,executable:null},null,null),true);
  assert.equal(managedReadbackMatches({version:null,executable:"/apps/app"},null,null),false);
  assert.equal(managedReadbackMatches({version:null,executable:null},undefined,null),false);
});
