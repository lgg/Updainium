import test from "node:test";
import assert from "node:assert/strict";
import {automaticConsent,setAutomaticConsent,automaticReviewRequired,automaticReviewToken,beginAutomaticAttempt,finishAutomaticAttempt} from "../src/lib/automaticConsent.ts";
const app={id:"app",url:"https://github.com/a/b",portableDirectory:"/apps/a",version:"1.3.0",assetName:"app.zip",assetUrl:"https://github.com/a/b/releases/download/1.3.0/app.zip",sha256:"a".repeat(64),releaseCheckSucceeded:true};
const configured=()=>setAutomaticConsent({enabled:true},app,true,true);
test("automatic journal survives JSON persistence and rejects a second claim",()=>{
  const first=configured(),pending=JSON.parse(JSON.stringify(beginAutomaticAttempt(first,app,"attempt","1.2.3")));
  assert.ok(automaticConsent(first,app));
  assert.equal(automaticConsent(pending,app),undefined);
  assert.equal(automaticReviewRequired(pending,app.id),true);
  assert.throws(()=>beginAutomaticAttempt(pending,app,"other","1.2.3"));
  assert.equal(finishAutomaticAttempt(pending,app,"attempt","1.2.3",false),pending);
  assert.ok(automaticConsent(setAutomaticConsent(pending,app,true),app));
});
test("only the exact verified result clears its claim, not changed bindings or malformed data",()=>{
  const pending=beginAutomaticAttempt(configured(),app,"attempt","1.2.3");
  for(const [source,id,from] of [[app,"other","1.2.3"],[app,"attempt","1.2.2"],[{...app,version:"1.4.0"},"attempt","1.2.3"],[{...app,portableDirectory:"/other"},"attempt","1.2.3"],[{...app,sha256:"b".repeat(64)},"attempt","1.2.3"],[{...app,assetUrl:"https://example.test/app.zip"},"attempt","1.2.3"],[{...app,assetName:"other.zip"},"attempt","1.2.3"]]){
    assert.equal(finishAutomaticAttempt(pending,source,id,from,true),pending);
  }
  const done=finishAutomaticAttempt(pending,app,"attempt","1.2.3",true);
  assert.equal(automaticReviewRequired(done,app.id),false);
  assert.equal(automaticConsent(done,app)?.allowUnsigned,true);
  const legacy=structuredClone(pending);delete legacy.apps.app.pendingAttempt.assetUrl;delete legacy.apps.app.pendingAttempt.assetName;
  assert.equal(automaticReviewRequired(legacy,app.id),true);
  assert.equal(finishAutomaticAttempt(legacy,app,"attempt","1.2.3",true),legacy);
  const invalid=structuredClone(pending);invalid.apps.app.pendingAttempt=null;
  assert.equal(automaticConsent(invalid,app),undefined);
  assert.equal(finishAutomaticAttempt(invalid,app,"attempt","1.2.3",true),invalid);
});
test("disabled or malformed consent and ambiguous routes cannot create automatic claims",()=>{
  const consent=configured();
  assert.throws(()=>beginAutomaticAttempt({...consent,enabled:false},app,"attempt","1.2.3"));
  for(const source of [{...app,trackingOnly:true},{...app,appIdentifier:"other"},{...app,updateAuthority:"vendor"},{...app,sha256:"bad"},{...app,assetUrl:""},{...app,assetName:""}]){
    assert.throws(()=>beginAutomaticAttempt(consent,source,"attempt","1.2.3"));
  }
  assert.throws(()=>beginAutomaticAttempt(consent,app,"constructor","1.2.3"));
  assert.throws(()=>beginAutomaticAttempt(consent,app,"attempt","0.1.0"));
});

test("disabling a pending automatic operation revokes consent but preserves review",()=>{
 const pending=beginAutomaticAttempt(configured(),app,"attempt","1.2.3");
 const disabled=setAutomaticConsent(pending,app,false);
 assert.equal(automaticConsent(disabled,app),undefined);
 assert.equal(automaticReviewRequired(disabled,app.id),true);
 assert.equal(automaticReviewToken(disabled,app.id),automaticReviewToken(pending,app.id));
 assert.deepEqual(Object.keys(disabled.apps.app),["pendingAttempt"]);
 assert.equal(finishAutomaticAttempt(disabled,app,"attempt","1.2.3",true),disabled);
 assert.notEqual(automaticReviewToken(beginAutomaticAttempt(configured(),app,"new-attempt","1.2.3"),app.id),automaticReviewToken(disabled,app.id));
 assert.equal(automaticReviewRequired(setAutomaticConsent(disabled,app,true),app.id),false);
});
test("late completion cannot clear a claim on a route no longer eligible for automation",()=>{
 const pending=beginAutomaticAttempt(configured(),app,"attempt","1.2.3");
 for(const patch of [{trackingOnly:true},{appIdentifier:"different"},{installerDirectory:"/other"}])
  assert.equal(finishAutomaticAttempt(pending,{...app,...patch},"attempt","1.2.3",true),pending);
});

test("malformed automatic binding, checksum or release policy cannot acquire consent or a claim",()=>{
 const raw=configured();
 for(const patch of [{portableDirectory:42},{url:""},{trackingOnly:"false"},{portableExecutable:[]},{installerDirectory:""},{appIdentifier:""},{launchEnvironment:{}}]){
  const source={...app,...patch};
  assert.equal(automaticConsent(raw,source),undefined);
  assert.throws(()=>setAutomaticConsent(raw,source,true));
 }
 assert.throws(()=>setAutomaticConsent(raw,app,"false"));
 assert.throws(()=>setAutomaticConsent(raw,app,true,"false"));
 for(const patch of [{sha256:"a".repeat(64)+"\n"},{sha256:42},{pinnedVersion:"1.3.0"},{skippedVersions:["1.3.0"]},{skippedVersions:"1.3.0"},{ignoreIndefinitely:true},{hashVerified:false},{verificationStatus:"failed"},{releasePrerelease:true},{releaseTag:"other"},{versionExtractionPattern:""}]){
  assert.throws(()=>beginAutomaticAttempt(raw,{...app,...patch},"attempt","1.2.3"));
 }
 const pending=beginAutomaticAttempt(raw,app,"attempt","1.2.3");
 assert.equal(finishAutomaticAttempt(pending,app,"attempt","1.2.3","true"),pending);
});

test("a durable claim requires a successful release check, current automation window and legacy skip equivalence",()=>{
 const raw=configured();
 for(const patch of [{releaseCheckSucceeded:undefined},{releaseCheckSucceeded:null},{releaseCheckSucceeded:false},{releaseCheckSucceeded:"true"},{skippedVersion:"v1.3.0"},{assetUrl:{}},{assetName:42}]){
   assert.throws(()=>beginAutomaticAttempt(raw,{...app,...patch},"attempt","1.2.3"));
 }
 assert.throws(()=>beginAutomaticAttempt({...raw,policy:{mode:"manual"}},app,"attempt","1.2.3"));
 assert.throws(()=>beginAutomaticAttempt({...raw,appPolicies:{app:{mode:"manual"}}},app,"attempt","1.2.3"));
 assert.equal(automaticReviewRequired(raw,app.id),false);
});
