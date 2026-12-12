import test from "node:test";
import assert from "node:assert/strict";
import {validReviewTag,externalReleaseReview} from "../src/lib/releaseReview.ts";

test("exact tags preserve case, slash and Unicode without becoming paths",()=>{
  for(const tag of ["v1","V1","release/版本+1","4.0.0.9","%2e%2e","x".repeat(1024),"界".repeat(341)]){
    assert.equal(validReviewTag(tag),true,tag);
    assert.deepEqual(externalReleaseReview(JSON.stringify({id:"app-1",tag})),{id:"app-1",tag});
  }
});
test("reject malformed tag identity before lookup",()=>{
  for(const tag of ["",".",".."," \t","\ufeff","v1\n","v1\u0085","\ud800","x".repeat(1025),"界".repeat(342),null,1,{}]){
    assert.equal(validReviewTag(tag),false);
    assert.throws(()=>externalReleaseReview(JSON.stringify({id:"app",tag})));
  }
});
test("reject unknown fields, prototype IDs and non-object payloads",()=>{
  for(const value of [null,[],{id:"../x",tag:"v1"},{id:"constructor",tag:"v1"},{id:"app",tag:"v1",assetUrl:"https://evil.example/x"},{id:"app"}]){
    assert.throws(()=>externalReleaseReview(JSON.stringify(value)));
  }
  assert.throws(()=>externalReleaseReview("{"));
});
