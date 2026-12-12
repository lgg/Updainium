import {test} from "node:test";
import assert from "node:assert/strict";
import {managedReviewKey,managedReviewActive,reviewedLeftovers} from "./managedReview.ts";
import {releaseReviewKey,verifiedImportFormat} from "./portableAdoption.ts";
const source={id:"app",url:"https://github.com/a/b",trackingOnly:true,version:"1",assetName:"app.zip",assetUrl:"https://example.test/app.zip",downloadPath:"/cache/app.zip",sha256:"a".repeat(64),hashVerified:true,releaseCheckSucceeded:true};
test("changing update authority invalidates pending managed or release reviews",()=>{
 const delegated={...source,updateAuthority:"vendor"};
 assert.notEqual(managedReviewKey(source,"relocate"),managedReviewKey(delegated,"relocate"));
 assert.notEqual(releaseReviewKey(source,"adoption"),releaseReviewKey(delegated,"adoption"));
 assert.equal(verifiedImportFormat(source,"windows"),".zip");
 for(const updateAuthority of ["vendor","unknown","store","launcher","os","manual","manager","updainium"]){
  assert.equal(verifiedImportFormat({...source,updateAuthority},"windows"),null);
 }
});

test("leftover confirmation freezes the exact reviewed row and rejects ambiguity",()=>{
 const row={path:"C:/Apps/old",kind:"managed-retired-package",location:"old",revision:"a".repeat(64)};
 const result=reviewedLeftovers([row],["old"],true);
 assert.equal(result.length,1);
 row.revision="b".repeat(64);
 assert.equal(result[0].revision,"a".repeat(64));
 assert.deepEqual(reviewedLeftovers([row,row],["old"],true),[]);
 assert.deepEqual(reviewedLeftovers([row],["old"],false),[]);
 assert.deepEqual(reviewedLeftovers([{...row,reason:"Protected"}],["old"],true),[]);
});

test("a change of executable, installer location or provider invalidates reviewed managed bindings",()=>{
 const base={id:"app",url:"https://github.com/a/b",portableDirectory:"C:/Apps/Test"};
 for(const patch of [{portableExecutable:"new.exe"},{installerDirectory:"C:/Other"},{privateProvider:"github"},{trackingOnly:true},{trackingOnly:"false" as unknown as boolean}]){
  assert.notEqual(managedReviewKey(base,"target"),managedReviewKey({...base,...patch},"target"));
 }
 assert.equal(managedReviewKey(base,"target"),managedReviewKey({...base,trackingOnly:false},"target"));
});

test("closing or changing a managed review invalidates queued work before native execution",()=>{
 const key=managedReviewKey(source,"target");
 assert.equal(managedReviewActive(key,key,false),true);
 assert.equal(managedReviewActive(key,key,true),false);
 assert.equal(managedReviewActive(key,managedReviewKey(source,"other"),false),false);
 assert.equal(managedReviewActive(key,managedReviewKey({...source,portableDirectory:"C:/other"},"target"),false),false);
});
