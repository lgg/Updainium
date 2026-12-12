import test from "node:test";
import assert from "node:assert/strict";
import {cargoPackageVersion,validateRequest,inspectCandidate,mergeVerified,validateArtifactProof,verifyCheckout,root,repository,baseBranch} from "../scripts/release-gate.mjs";
const sha="a".repeat(40),base="b".repeat(40),parent="c".repeat(40),tree="d".repeat(40),merged="e".repeat(40);
const tag="v2.0.1",branch="release/"+tag;
const request={schema:4,profile:"windows-portable",pr:20,tag,branch,sourceSha:parent,baseSha:base};
function fixture({draft=false,wrongTree=false,wrongParent=false,baseMoved=false,behind=false,alreadyMerged=false,deletedBranch=false,hiddenMergeSetting=false,mergeSetting=true}={}){
 let done=alreadyMerged,calls=[];
 const api=async(path,options={})=>{
  calls.push([path,options.method??"GET"]);
  if(path===root+"/pulls/20")return {number:20,state:done?"closed":"open",merged:done,draft,merge_commit_sha:done?merged:null,head:{repo:{full_name:repository},ref:branch,sha},base:{repo:{full_name:repository},ref:baseBranch,sha:base}};
  if(path===root+"/git/ref/heads/"+branch){if(done&&deletedBranch)throw Error("Branch deleted after merge");return {object:{sha}};}
  if(path===root+"/git/ref/heads/"+baseBranch)return {object:{sha:done?merged:baseMoved?"f".repeat(40):base}};
  if(path===root+"/git/commits/"+sha)return {tree:{sha:tree},parents:[{sha:parent}]};
  if(path===root+"/git/commits/"+merged)return {tree:{sha:wrongTree?"f".repeat(40):tree},parents:[{sha:wrongParent?parent:base},{sha}]};
  if(path.startsWith(root+"/compare/"))return {merge_base_commit:{sha:base},behind_by:behind?1:0,status:behind?"diverged":"ahead"};
  if(path===root)return hiddenMergeSetting?{}:{allow_merge_commit:mergeSetting};
  if(path===root+"/pulls/20/merge"){assert.equal(options.method,"PUT");assert.equal(options.json.sha,sha);assert.equal(options.json.merge_method,"merge");done=true;return {merged:true,sha:merged};}
  throw Error("Unexpected request "+path);
 };
 return {api,calls};
}
test("request requires new immutable version and authorized base",()=>{
 validateRequest(request,"2.0.1");
 for(const bad of [{schema:2},{tag:"v2.0.0"},{baseSha:null},{sourceSha:"master"},{pr:0},{pr:"20"},{branch:"master"},{branch:"release/v2.0.0"},{tag:"v2.0.1-beta"}])assert.throws(()=>validateRequest({...request,...bad},"2.0.1"));
});
test("preflight is read-only and refuses draft, changed base or missing ancestry",async()=>{
 const good=fixture();assert.equal((await inspectCandidate(good.api,request,sha,tree)).tree,tree);
 assert.ok(good.calls.every(([,method])=>method==="GET"));
 for(const opts of [{draft:true},{baseMoved:true},{behind:true}]){const bad=fixture(opts);await assert.rejects(mergeVerified(bad.api,request,sha,tree));assert.ok(bad.calls.every(([,method])=>method==="GET"));}
});
test("only exact merged tree and parents authorize publication; merged retry is read-only",async()=>{
 const good=fixture();assert.equal(await mergeVerified(good.api,request,sha,tree),merged);
 assert.equal(good.calls.filter(([,method])=>method==="PUT").length,1);
 for(const opts of [{wrongTree:true},{wrongParent:true}])await assert.rejects(mergeVerified(fixture(opts).api,request,sha,tree));
 const retry=fixture({alreadyMerged:true,deletedBranch:true});assert.equal(await mergeVerified(retry.api,request,sha,tree),merged);assert.ok(retry.calls.every(([,method])=>method==="GET"));
});
test("artifact digest proof is independent of the downloaded checksum file",()=>{
 const zip="Updainium_2.0.1_x64_portable.zip",hash="a".repeat(64),sum="b".repeat(64);
 const files=new Map([[zip,{digest:hash}],["SHA256SUMS",{digest:sum}]]);
 const env={VERIFIED_TREE:tree,VERIFIED_ZIP_SHA256:hash,VERIFIED_CHECKSUMS_SHA256:sum};
 validateArtifactProof(files,zip,env);
 assert.throws(()=>validateArtifactProof(files,zip,{...env,VERIFIED_ZIP_SHA256:sum}));
 assert.throws(()=>validateArtifactProof(files,zip,{...env,VERIFIED_TREE:""}));
});

test("checkout proof rejects a different head, tree or dirty source",()=>{
 const git=(...args)=>args[0]==="status"?"":args[1]==="HEAD"?sha:tree;
 assert.equal(verifyCheckout(git,sha,tree),tree);
 assert.throws(()=>verifyCheckout(git,base,tree));
 assert.throws(()=>verifyCheckout(git,sha,base));
 assert.throws(()=>verifyCheckout((...args)=>args[0]==="status"?" M src/lib/catalog.ts":git(...args),sha,tree));
 assert.throws(()=>verifyCheckout((...args)=>args[0]==="status"?"?? injected.ts":git(...args),sha,tree));
});

test("Cargo version gate accepts LF and Windows CRLF without relaxing package identity",()=>{
 const fixture=`[package]\nname = "updainium"\nversion = "2.0.1"\n`;
 for(const source of [fixture,fixture.replaceAll("\n","\r\n")]){
  assert.equal(cargoPackageVersion(source),"2.0.1");
  assert.equal(cargoPackageVersion(source.replace("2.0.1","2.0.0")),"2.0.0");
  assert.equal(cargoPackageVersion(source.replace('"updainium"','"other"')),undefined);
 }
 assert.equal(cargoPackageVersion('name = "updainium"\nversion = "2.0.1" trailing'),undefined);
});

test("scoped Actions token may omit merge preferences, but never bypasses exact merge proof",async()=>{
 const scoped=fixture({hiddenMergeSetting:true});
 assert.equal((await inspectCandidate(scoped.api,request,sha,tree)).tree,tree);
 assert.ok(scoped.calls.every(([,method])=>method==="GET"));
 assert.equal(await mergeVerified(scoped.api,request,sha,tree),merged);
 for(const value of [false,null,"true"]){const blocked=fixture({mergeSetting:value});await assert.rejects(mergeVerified(blocked.api,request,sha,tree));assert.ok(blocked.calls.every(([,method])=>method==="GET"));}
 for(const opts of [{wrongTree:true},{wrongParent:true}])await assert.rejects(mergeVerified(fixture({...opts,hiddenMergeSetting:true}).api,request,sha,tree));
});

test("future stable versions and PRs are not hardcoded",()=>{
 const future={...request,pr:79,tag:"v3.4.5",branch:"release/v3.4.5"};
 validateRequest(future,"3.4.5");
 for(const version of ["3.4.5-beta.1","3.4.5+meta","03.4.5"])assert.throws(()=>validateRequest({...future,tag:"v"+version,branch:"release/v"+version},version));
});
