import test from "node:test";
import assert from "node:assert/strict";
import {externalVersionPolicy,applyExactVersionPolicy,versionPolicySignature} from "../src/lib/releaseReview.ts";
const request=(operation,version)=>externalVersionPolicy(JSON.stringify({id:"app",operation,...(version===undefined?{}:{version})}));
test("explicit version policies preserve opaque native and provider identities",()=>{
  const row={id:"app",pinnedVersion:"v1",skippedVersion:"v1.0",skippedVersions:["v2"],url:"https://github.com/a/b"};
  const next=applyExactVersionPolicy(row,request("pin","2:1.0-1"));
  assert.equal(next.pinnedVersion,"2:1.0-1");assert.equal(next.url,row.url);
  assert.notEqual(versionPolicySignature(next),versionPolicySignature(row));
  assert.equal(applyExactVersionPolicy(next,request("unpin")).pinnedVersion,undefined);
  const skipped=applyExactVersionPolicy(row,request("skip","v3"));
  assert.deepEqual(skipped.skippedVersions,["v2","v3"]);assert.equal(skipped.skippedVersion,"v1.0");
  assert.deepEqual(applyExactVersionPolicy(skipped,request("unskip","v3")).skippedVersions,["v2"]);
  assert.equal(applyExactVersionPolicy(row,request("unskip","v1.0")).skippedVersion,undefined);
  assert.equal(applyExactVersionPolicy(row,request("unskip","1.0")).skippedVersion,"v1.0");
});
test("reject malformed requests, changed IDs and unbounded skip lists",()=>{
  for(const payload of [{id:"app",operation:"skip"},{id:"app",operation:"unpin",version:"1"},{id:"app",operation:"install",version:"1"},{id:"../x",operation:"unpin"},{id:"app",operation:"pin",version:"1",extra:true}])assert.throws(()=>externalVersionPolicy(JSON.stringify(payload)));
  assert.throws(()=>applyExactVersionPolicy({id:"other"},request("pin","v1")));
  assert.throws(()=>applyExactVersionPolicy({id:"app",skippedVersions:Array.from({length:1000},(_,i)=>"v"+i)},request("skip","new")));
});


test("malformed native policy fails closed before floating installs or updates",async()=>{
  const {nativeVersionBlocked,nativeInstallAllowed}=await import("../src/lib/packageIdentity.ts");
  for(const policy of [{pinnedVersion:""},{skippedVersion:false},{skippedVersions:"v1"},{skippedVersions:["v1","v1"]},{skippedVersions:[null]}]){
    assert.equal(nativeVersionBlocked(policy,"v2"),true);
    assert.equal(nativeInstallAllowed(policy),false);
  }
  assert.equal(nativeVersionBlocked({skippedVersion:"v1"},"1"),false);
});

test("exact version edits reject malformed existing skip policies instead of narrowing them",()=>{
 for(const policy of [{skippedVersions:"v2"},{skippedVersions:["v2","v2"]},{skippedVersion:false}]){
   assert.throws(()=>applyExactVersionPolicy({id:"app",...policy},request("skip","v3")));
   assert.throws(()=>applyExactVersionPolicy({id:"app",...policy},request("unskip","v2")));
 }
 assert.throws(()=>request("pin","v1\u0085"));
 assert.throws(()=>request("pin","é".repeat(513)));
 assert.throws(()=>request("pin","v1\ud800"));
 assert.throws(()=>externalVersionPolicy(JSON.stringify({id:"app\n",operation:"unpin"})));
});
