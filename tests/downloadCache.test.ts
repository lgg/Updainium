import {test} from "node:test";
import assert from "node:assert/strict";
import {hasVerifiedCacheEvidence,refreshedCache,downloadedCache,failedCache,mergeDownloadCache,recheckedCache,uncheckedCache,downloadVerificationFailure,type CacheFields} from "../src/lib/downloadCache.ts";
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

test("rechecking unsigned cache never accepts changed bytes as fresh evidence",()=>{
 const valid=recheckedCache(prior,digest.toUpperCase());
 assert.equal(valid.ok,true);assert.equal(valid.fields.verificationStatus,"unavailable");
 for(const computed of ["b".repeat(64),"invalid",null]){
  const result=recheckedCache(prior,computed);
  assert.equal(result.ok,false);assert.equal(result.fields.downloadPath,undefined);
  assert.equal(result.fields.signatureIdentity,undefined);
 }
 assert.equal(recheckedCache({...prior,sha256:digest},"b".repeat(64)).ok,false);
});
test("failed local checks clear stale verification without erasing retry path",()=>{
 const pending=uncheckedCache(prior);
 assert.equal(pending.downloadPath,prior.downloadPath);assert.equal(pending.hashVerified,undefined);
 assert.equal(pending.verificationStatus,"pending");assert.equal(pending.signatureIdentity,undefined);
 assert.equal(mergeDownloadCache({...prior,downloadPath:"/cache/new"},prior,pending).downloadPath,"/cache/new");
 assert.equal(downloadVerificationFailure("network timeout"),undefined);
 assert.equal(downloadVerificationFailure("Download failed SHA-256 verification. Expected "+digest+", got "+"b".repeat(64)+".")?.downloadedSha256,"b".repeat(64));
});

test("contradictory or explicitly non-verified cache evidence is never shown as verified",()=>{
 for(const value of [null,{}, {hashVerified:false,verificationStatus:"verified"},{hashVerified:true,verificationStatus:"failed"},{hashVerified:true,verificationStatus:"pending"},{hashVerified:true,verificationStatus:"unavailable"},{hashVerified:"true",verificationStatus:"verified"}]){
  assert.equal(hasVerifiedCacheEvidence(value as CacheFields),false);
 }
 for(const value of [{hashVerified:true},{verificationStatus:"verified"},{hashVerified:true,verificationStatus:"verified"}])assert.equal(hasVerifiedCacheEvidence(value),true);
});

test("metadata refresh retains only coherent existing evidence (shared native fixture)",async()=>{
 const {readFileSync}=await import("node:fs");
 const cases=JSON.parse(readFileSync(new URL("./fixtures/cache-refresh-evidence.json",import.meta.url),"utf8"));
 for(const row of cases){
  const result=refreshedCache(row.source,row.same,row.expected??undefined);
  assert.equal(result.verificationStatus,row.status,row.name);
  assert.equal(result.hashVerified??null,row.hash,row.name);
  assert.equal(!!result.downloadPath,row.retainPath,row.name);
  if(row.status==="failed"||!row.same){assert.equal(result.signatureStatus,"unavailable",row.name);assert.equal(result.signatureIdentity,undefined,row.name);}
 }
});


test("manual hashing cannot establish trust in an unrecorded unsigned cache file",()=>{
 const unrecorded={downloadPath:"/cache/unknown"};
 const result=recheckedCache(unrecorded,digest);
 assert.equal(result.ok,false);assert.equal(result.fields.downloadPath,undefined);
 assert.equal(result.fields.verificationStatus,"failed");
 assert.equal(result.fields.hashVerified,false);
 const published=recheckedCache({...unrecorded,sha256:digest},digest);
 assert.equal(published.ok,true);assert.equal(published.fields.hashVerified,true);
 assert.equal(recheckedCache({...unrecorded,sha256:digest},"b".repeat(64)).ok,false);
 assert.equal(recheckedCache({...unrecorded,sha256:"not-a-digest"},digest).ok,false);
});
