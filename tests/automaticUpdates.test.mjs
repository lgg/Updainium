import test from "node:test";import assert from "node:assert/strict";
import {automaticCandidate,automaticConsent,setAutomaticConsent,sameMajorUpgrade,automaticSignatureAllowed,automaticReviewRequired,beginAutomaticAttempt,finishAutomaticAttempt} from "../src/lib/automaticUpdates.ts";
const app={id:"app",url:"https://github.com/a/b",portableDirectory:"C:/apps/a",version:"1.3.0",assetName:"a.zip",assetUrl:"https://github.com/a/b/releases/download/1.3.0/a.zip",sha256:"a".repeat(64),releaseCheckSucceeded:true};
test("global and exact local consent are required",()=>{const allowed=setAutomaticConsent({enabled:true},app,true);assert.equal(automaticCandidate(allowed,app,"1.2.3","windows"),true);assert.equal(automaticCandidate({...allowed,enabled:false},app,"1.2.3","windows"),false);assert.equal(automaticCandidate(allowed,{...app,portableDirectory:"C:/other"},"1.2.3","windows"),false);assert.equal(automaticCandidate(allowed,{...app,pinnedVersion:"1.2.3"},"1.2.3","windows"),false);assert.equal(automaticCandidate(allowed,app,"0.9.0","windows"),false);assert.equal(automaticCandidate(allowed,app,"1.2.3","android"),false);});
test("unsigned permission is separate and unknown trust remains manual",()=>{const a=automaticConsent(setAutomaticConsent({},app,true,true),app);assert.ok(a);assert.equal(automaticSignatureAllowed(a,"unsigned"),true);assert.equal(automaticSignatureAllowed(a,"unsupported"),true);assert.equal(automaticSignatureAllowed(a,"trust-unknown"),false);assert.equal(automaticSignatureAllowed(a,"invalid"),false);assert.equal(sameMajorUpgrade("1.2.3","1.3.0-beta"),false);});

test("shared native/GUI numeric gate fixture",async()=>{
 const {readFileSync}=await import("node:fs");
 const cases=JSON.parse(readFileSync(new URL("./fixtures/numeric-version-gate.json",import.meta.url),"utf8"));
 for(const [from,to,allowed] of cases)assert.equal(sameMajorUpgrade(from,to),allowed,`${from} -> ${to}`);
});

test("numeric automation does not accept trailing newline",()=>{assert.equal(sameMajorUpgrade("1.2\n","1.3"),false);assert.equal(sameMajorUpgrade("1.2","1.3\n"),false);});

test("ambiguous managed routes and malformed release identity never authorize automation",()=>{
 const raw=setAutomaticConsent({enabled:true},app,true);
 for(const row of [{...app,installerDirectory:"C:/other"},{...app,id:"constructor"}]){
  assert.equal(automaticConsent(raw,row),undefined);assert.throws(()=>setAutomaticConsent(raw,row,true));
 }
 for(const row of [{...app,releaseTag:"other"},{...app,releasePrerelease:"false"}])assert.equal(automaticCandidate(raw,row,"1.2.3","windows"),false);
});

test("launch overrides must match explicit authorization; old empty bindings remain compatible",()=>{
 const raw=setAutomaticConsent({enabled:true},app,true);
 const legacy=structuredClone(raw);delete legacy.apps.app.binding.launchArguments;delete legacy.apps.app.binding.launchEnvironment;
 assert.ok(automaticConsent(legacy,app));
 const changed={...app,launchArguments:"--flag",launchEnvironment:"A=B"};
 assert.equal(automaticConsent(legacy,changed),undefined);assert.equal(automaticConsent(raw,changed),undefined);
 const reviewed=setAutomaticConsent(raw,changed,true);
 assert.ok(automaticConsent(reviewed,changed));assert.equal(automaticConsent(reviewed,{...changed,launchArguments:"--other"}),undefined);
});

test("durable automatic attempt prevents repeat even after history is evicted",()=>{
 const raw=setAutomaticConsent({enabled:true},app,true);
 const pending=beginAutomaticAttempt(raw,app,"attempt","1.2.3");
 assert.equal(automaticReviewRequired(pending,app.id),true);
 assert.equal(automaticConsent(pending,app),undefined);
 assert.equal(automaticCandidate(pending,app,"1.2.3","windows"),false);
 assert.throws(()=>beginAutomaticAttempt(pending,app,"retry","1.2.3"));
 assert.equal(finishAutomaticAttempt(pending,app,"attempt","1.2.3",false),pending);
 assert.equal(finishAutomaticAttempt(pending,app,"wrong","1.2.3",true),pending);
 assert.equal(finishAutomaticAttempt(pending,{...app,version:"1.4.0"},"attempt","1.2.3",true),pending);
 assert.ok(automaticConsent(finishAutomaticAttempt(pending,app,"attempt","1.2.3",true),app));
 assert.ok(automaticConsent(setAutomaticConsent(pending,app,true),app));
 const malformed=structuredClone(raw);malformed.apps.app.pendingAttempt=null;
 assert.equal(automaticConsent(malformed,app),undefined);
});
