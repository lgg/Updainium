import test from "node:test";
import assert from "node:assert/strict";
import {validVersionIdentity,validExactVersionPolicy,validSkippedVersions} from "../src/lib/versionIdentity.ts";
import {validReviewTag,externalVersionPolicy,applyExactVersionPolicy} from "../src/lib/releaseReview.ts";
test("exact identity validators reject malformed Unicode and oversized UTF-8 data",()=>{
 for(const value of [null,42,""," ","v1\n","v1\u0085","v1\ud800","é".repeat(513)])assert.equal(validVersionIdentity(value),false);
 for(const value of ["v1.0.0+build.2","release/v2","2:1.0-1","é".repeat(512)])assert.equal(validVersionIdentity(value),true);
 assert.equal(validReviewTag(".."),false);
 assert.equal(validReviewTag("v1\udc00"),false);
});
test("policy validation preserves exact distinct tags and legacy empty values",()=>{
 assert.equal(validExactVersionPolicy({skippedVersion:"",skippedVersions:["v1","1"]}),true);
 for(const policy of [{pinnedVersion:""},{skippedVersion:false},{skippedVersions:"v1"},{skippedVersions:["v1","v1"]}])assert.equal(validExactVersionPolicy(policy),false);
 assert.equal(validSkippedVersions(Array.from({length:1001},(_,i)=>"v"+i)),false);
 const row={id:"app",skippedVersions:"v2"};
 assert.throws(()=>applyExactVersionPolicy(row,{id:"app",operation:"skip",version:"v3"}));
 assert.throws(()=>externalVersionPolicy(JSON.stringify({id:"app\n",operation:"unpin"})));
});
