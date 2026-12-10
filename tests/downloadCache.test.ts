import {test} from "node:test";
import assert from "node:assert/strict";
import {downloadedCache,failedCache,mergeDownloadCache,type CacheFields} from "../src/lib/downloadCache.ts";
const digest="a".repeat(64);
const prior:CacheFields={downloadPath:"/cache/old",downloadedSha256:digest,hashVerified:true,verificationStatus:"verified",signatureStatus:"valid",signatureIdentity:"publisher"};
test("unchanged or failed-before-transfer result preserves existing evidence",()=>{
 assert.equal(mergeDownloadCache(prior,prior,{...prior}),prior);
 const newer={...prior,downloadPath:"/cache/newer"};
 assert.equal(mergeDownloadCache(newer,prior,failedCache()),newer);
});
test("only complete native download observations publish new evidence",()=>{
 for(const bad of [null,{path:"",sha256:digest,verified:true},{path:"/cache/new",sha256:"bad",verified:true},{path:"/cache/new",sha256:digest,verified:false},{path:"/cache/new",sha256:"b".repeat(64),verified:true}]){
  const value=downloadedCache({...prior,sha256:digest},bad);
  assert.equal(value.ok,false);assert.equal(value.fields.downloadPath,undefined);
  assert.equal(value.fields.verificationStatus,"failed");
  assert.equal(value.fields.signatureIdentity,undefined);
 }
 const value=downloadedCache({...prior,sha256:digest},{path:"/cache/new",sha256:digest.toUpperCase(),verified:true});
 assert.equal(value.ok,true);assert.equal(value.fields.downloadedSha256,digest);assert.equal(value.fields.hashVerified,true);
 assert.equal(value.fields.signatureIdentity,undefined);
 assert.equal(mergeDownloadCache(prior,prior,value.fields).downloadPath,"/cache/new");
});
test("unsigned downloads never invent published verification or carry stale signatures",()=>{
 const value=downloadedCache(prior,{path:"/cache/old",sha256:"b".repeat(64),verified:true});
 assert.equal(value.ok,true);assert.equal(value.fields.hashVerified,undefined);assert.equal(value.fields.verificationStatus,"unavailable");
 assert.equal(value.fields.signatureStatus,"unavailable");assert.equal(value.fields.signatureIdentity,undefined);
 const same=downloadedCache({...prior,sha256:digest},{path:"/cache/old",sha256:digest,verified:true});
 assert.equal(same.fields.signatureIdentity,"publisher");
});


test("an explicitly malformed published checksum cannot be downgraded to unavailable verification",()=>{
 for(const sha256 of ["","sha256:","not-a-digest","a".repeat(63),digest+"\n"]){
  const result=downloadedCache({...prior,sha256},{path:"/cache/new",sha256:digest,verified:true});
  assert.equal(result.ok,false);assert.equal(result.fields.verificationStatus,"failed");assert.equal(result.fields.downloadPath,undefined);
 }
 assert.equal(downloadedCache({...prior,sha256:"sha256:"+digest.toUpperCase()},{path:"/cache/new",sha256:digest,verified:true}).ok,true);
});


test("a trailing line break is not part of a valid artifact digest",()=>{
 assert.equal(downloadedCache(prior,{path:"/cache/new",sha256:digest+"\n",verified:true}).ok,false);
});
