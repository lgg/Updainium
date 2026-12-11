import {test} from "node:test";
import assert from "node:assert/strict";
import {rpmRepositoryObservation,rpmRepositoryValid} from "../src/lib/nativeRepositoryEvidence.ts";
import type {NativeQueryResult,PackageIdentity} from "../src/lib/packageIdentity.ts";

const identity:PackageIdentity={manager:"dnf",id:"curl.x86_64",source:"rpm",scope:"system"};
const row={id:identity.id,source:identity.source,scope:identity.scope,version:"0:1.0-1",repository:"updates"};
const result=(packages:NativeQueryResult["packages"],truncated=false):NativeQueryResult=>({manager:"dnf",packages,truncated});

test("repository IDs are literal ASCII tokens without newline or wildcard",()=>{
  for(const id of ["fedora","updates-testing","fedora.42","repo_1","a".repeat(128)])assert.equal(rpmRepositoryValid(id),true);
  for(const id of ["","updates\n","updates\r"," updates","updates ","--repo","a*","a,b","@System","https://example.org","a".repeat(129),null,1])assert.equal(rpmRepositoryValid(id),false);
});
test("exact installed origin never hides competing or missing proof",()=>{
  assert.deepEqual(rpmRepositoryObservation(result([row]),identity,"updates",false).packages,[row]);
  assert.throws(()=>rpmRepositoryObservation(result([{...row,repository:undefined}]),identity,"updates",false));
  assert.throws(()=>rpmRepositoryObservation(result([{...row,repository:"fedora"}]),identity,"updates",false));
  assert.throws(()=>rpmRepositoryObservation(result([row,row]),identity,"updates",false));
  assert.throws(()=>rpmRepositoryObservation(result([{...row,scope:"user"}]),identity,"updates",false));
  assert.throws(()=>rpmRepositoryObservation(result([{...row,source:"other"}]),identity,"updates",false));
});
test("absence is complete only when the independent inventory is complete",()=>{
  assert.equal(rpmRepositoryObservation(result([]),identity,"updates",false).truncated,false);
  assert.equal(rpmRepositoryObservation(result([],true),identity,"updates",false).truncated,true);
  assert.equal(rpmRepositoryObservation(result([]),identity,"updates",true).truncated,true);
});
test("updates filter reviewed source while preserving original completeness",()=>{
  const candidate={...row,version:"0:2.0-1"};
  const competing={...row,version:"0:3.0-1",repository:"fedora"};
  assert.deepEqual(rpmRepositoryObservation(result([competing,candidate]),identity,"updates",true).packages,[candidate]);
  assert.equal(rpmRepositoryObservation(result([competing]),identity,"updates",true).truncated,true);
  assert.equal(rpmRepositoryObservation(result([candidate],true),identity,"updates",true).truncated,true);
  assert.throws(()=>rpmRepositoryObservation(result([candidate,{...candidate,version:"0:4.0-1"}]),identity,"updates",true));
  assert.throws(()=>rpmRepositoryObservation(result([candidate,{...competing,repository:undefined}]),identity,"updates",true));
});
test("mismatched manager and malformed slot cannot authorize observations",()=>{
  assert.throws(()=>rpmRepositoryObservation({...result([row]),manager:"apt"},identity,"updates",false));
  assert.throws(()=>rpmRepositoryObservation(result([row]),{...identity,manager:"apt"},"updates",false));
  assert.throws(()=>rpmRepositoryObservation(result([row]),{...identity,scope:"user"},"updates",false));
  assert.throws(()=>rpmRepositoryObservation(result([row]),{...identity,variant:"x86_64"},"updates",false));
});
