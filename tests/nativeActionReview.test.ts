import {test} from "node:test";
import assert from "node:assert/strict";
import {reviewNativeAction,reviewNativeInstallOrUpdate,type NativeObservationState} from "../src/lib/nativeActionReview.ts";
import type {TrackedSource} from "../src/lib/catalog.ts";
const source:TrackedSource={id:"app",repo:"winget/Vendor.App",url:"pkg://winget/Vendor.App?source=winget&scope=user",packageIdentity:{manager:"winget",id:"Vendor.App",source:"winget",scope:"user"},version:"2",releaseCheckSucceeded:true,assetUrl:"",assetName:"",checkedAt:"",error:""};
const state:NativeObservationState={enabled:true,installed:"1",installedComplete:true,updatesComplete:true};

test("a native action review binds exact observations, identity, options and policy",()=>{
  const plan=reviewNativeInstallOrUpdate(source,state)!;
  assert.equal(plan.kind,"update");
  assert.equal(plan.expectedInstalled,"1");
  assert.equal(plan.target,"2");
  assert.notEqual(reviewNativeAction({...source,nativeOptions:{architecture:"x64"}},state,"update")?.key,plan.key);
  assert.notEqual(reviewNativeAction({...source,skippedVersions:["0"]},state,"update")?.key,plan.key);
  assert.notEqual(reviewNativeAction(source,{...state,installed:"0"},"update")?.key,plan.key);
  assert.equal(reviewNativeAction({...source,version:"1"},state,"update"),undefined);
  assert.equal(reviewNativeAction({...source,pinnedVersion:"1"},state,"update"),undefined);
  assert.equal(reviewNativeAction(source,{...state,enabled:false},"update"),undefined);
  assert.equal(reviewNativeAction(source,{...state,updatesComplete:false},"update"),undefined);
  assert.equal(reviewNativeAction(source,{...state,installedComplete:false},"uninstall"),undefined);
});
test("initial installation must be explicitly absent and comply with policy",()=>{
  const absent={...state,installed:null,updatesComplete:false};
  assert.equal(reviewNativeInstallOrUpdate(source,absent)?.kind,"install");
  assert.equal(reviewNativeInstallOrUpdate(source,{...absent,installedComplete:false}),undefined);
  assert.equal(reviewNativeInstallOrUpdate({...source,pinnedVersion:"1"},absent),undefined);
  assert.equal(reviewNativeInstallOrUpdate({...source,pinnedVersion:"1",nativeOptions:{installVersion:"1"}},absent)?.kind,"install");
  assert.equal(reviewNativeAction(source,state,"install"),undefined);
  assert.equal(reviewNativeAction(source,{...state,installed:undefined},"uninstall"),undefined);
});

test("native action review rejects tracking-only and conflicting direct or managed routes",()=>{
  for(const patch of [{trackingOnly:true},{appIdentifier:"Vendor.App"},{portableDirectory:"C:/App"},{installerDirectory:"C:/App"},{privateProvider:"github" as const},{launchArguments:"--flag"},{updateAuthority:"vendor" as const}]){
    for(const kind of ["update","uninstall"] as const)assert.equal(reviewNativeAction({...source,...patch},state,kind),undefined);
    assert.equal(reviewNativeAction({...source,...patch},{...state,installed:null},"install"),undefined);
  }
  assert.notEqual(reviewNativeAction({...source,updateAuthority:"manager"},state,"update")?.key,reviewNativeAction(source,state,"update")?.key);
});
