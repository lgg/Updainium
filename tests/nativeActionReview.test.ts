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

test("observed native versions are only command-constrained when used as argv",()=>{
  const brew:TrackedSource={...source,repo:"homebrew/homebrew/cask/example",url:"pkg://homebrew/homebrew%2Fcask%2Fexample?source=cask&scope=prefix",packageIdentity:{manager:"homebrew",id:"homebrew/cask/example",source:"cask",scope:"prefix"},version:"1.3,456"};
  const observed={...state,installed:"1.2,345"};
  assert.equal(reviewNativeAction(brew,observed,"update")?.target,"1.3,456");
  assert.equal(reviewNativeAction(brew,observed,"uninstall")?.expectedInstalled,"1.2,345");
  assert.equal(reviewNativeAction(source,observed,"uninstall"),undefined);
  assert.equal(reviewNativeAction(source,observed,"update")?.expectedInstalled,"1.2,345");
  assert.equal(reviewNativeAction({...source,version:"2,3"},observed,"update"),undefined);
  assert.equal(reviewNativeAction(brew,{...observed,installed:"1\n2"},"update"),undefined);
});

test("floating native updates cannot bypass reviewed pin or skip restrictions",()=>{
 const brew:TrackedSource={...source,packageIdentity:{manager:"homebrew",id:"homebrew/core/example",source:"formula",scope:"prefix"}};
 assert.ok(reviewNativeAction(brew,state,"update"));
 for(const patch of [{pinnedVersion:"2"},{skippedVersion:"0"},{skippedVersions:["0"]}])assert.equal(reviewNativeAction({...brew,...patch},state,"update"),undefined);
 assert.ok(reviewNativeAction({...source,skippedVersions:["0"]},state,"update"));
});
test("APT initial installation requires an explicit exact version",()=>{
 const apt:TrackedSource={...source,packageIdentity:{manager:"apt",id:"curl:amd64",source:"apt",scope:"system"}};
 const absent={...state,installed:null};
 assert.equal(reviewNativeAction(apt,absent,"install"),undefined);
 assert.ok(reviewNativeAction({...apt,nativeOptions:{installVersion:"1:2.0-1"}},absent,"install"));
 assert.equal(reviewNativeAction({...apt,nativeOptions:{installVersion:"--force"}},absent,"install"),undefined);
});

test("APT removal needs complete exact installed evidence",()=>{
 const apt:TrackedSource={...source,packageIdentity:{manager:"apt",id:"curl:amd64",source:"apt",scope:"system"}};
 assert.equal(reviewNativeAction(apt,state,"uninstall")?.expectedInstalled,"1");
 assert.equal(reviewNativeAction(apt,{...state,installedComplete:false},"uninstall"),undefined);
 assert.equal(reviewNativeAction(apt,{...state,installed:null},"uninstall"),undefined);
});

test("Chocolatey and RPM initial installs require reviewed exact versions",()=>{
 for(const identity of [{manager:"chocolatey",id:"git",source:"local",scope:"prefix"},{manager:"dnf",id:"curl.x86_64",source:"rpm",scope:"system"}] as const){
  const app:TrackedSource={...source,packageIdentity:identity};
  const absent={...state,installed:null};
  assert.equal(reviewNativeAction(app,absent,"install"),undefined);
  assert.ok(reviewNativeAction({...app,nativeOptions:{installVersion:"0:2.0-1"}},absent,"install"));
 }
});
test("system Flatpak and global Scoop preserve reviewed scope",()=>{
 for(const identity of [{manager:"flatpak",id:"org.example.App",source:"flathub",scope:"system",variant:"x86_64/stable"},{manager:"scoop",id:"git",source:"main",scope:"machine"}] as const){
  const app:TrackedSource={...source,packageIdentity:identity,...(identity.manager==="flatpak"?{nativeInstalledRevision:"a".repeat(64),nativeTargetRevision:"b".repeat(64)}:{})};
  assert.equal(reviewNativeAction(app,state,"update")?.identity.scope,identity.scope);
 }
});

test("revision-only Snap updates require exact distinct reviewed revisions",()=>{
 const app:TrackedSource={...source,packageIdentity:{manager:"snap",id:"curl",source:"snap",scope:"system"},version:"1",nativeInstalledRevision:"123",nativeTargetRevision:"124"};
 const reviewed=reviewNativeAction(app,state,"update");
 assert.equal(reviewed?.expectedRevision,"123");assert.equal(reviewed?.targetRevision,"124");
 assert.equal(reviewNativeAction({...app,nativeTargetRevision:"123"},state,"update"),undefined);
 assert.equal(reviewNativeAction({...app,nativeTargetRevision:undefined},state,"update"),undefined);
 assert.notEqual(reviewNativeAction({...app,nativeTargetRevision:"125"},state,"update")?.key,reviewed?.key);
});
test("RPM removal binds an exact non-core installed EVR",()=>{
 const app:TrackedSource={...source,packageIdentity:{manager:"dnf",id:"curl.x86_64",source:"rpm",scope:"system"}};
 assert.equal(reviewNativeAction(app,state,"uninstall"),undefined);
 assert.ok(reviewNativeAction(app,{...state,installed:"0:1.2-3"},"uninstall"));
 assert.equal(reviewNativeAction({...app,packageIdentity:{...app.packageIdentity!,id:"kernel-core.x86_64"}},{...state,installed:"0:1.2-3"},"uninstall"),undefined);
});

test("RPM repository choice is part of the reviewed operation",()=>{
 const app:TrackedSource={...source,packageIdentity:{manager:"dnf",id:"curl.x86_64",source:"rpm",scope:"system"},version:"0:2.0-1"};
 const observed={...state,installed:"0:1.0-1"};
 const first=reviewNativeAction({...app,nativeOptions:{rpmRepository:"fedora"}},observed,"update");
 const second=reviewNativeAction({...app,nativeOptions:{rpmRepository:"updates"}},observed,"update");
 assert.ok(first&&second);assert.notEqual(first.key,second.key);
});

import {nativeVersionState} from "../src/lib/packageIdentity.ts";
test("revision-aware status cannot certify incomplete or contradictory updates",()=>{
 const app:TrackedSource={...source,packageIdentity:{manager:"snap",id:"curl",source:"snap",scope:"system"},version:"1",nativeInstalledRevision:"123",nativeTargetRevision:"124"};
 assert.equal(nativeVersionState(app,"1"),"update-available");
 assert.equal(nativeVersionState({...app,skippedVersion:"1"},"1"),"blocked");
 assert.equal(nativeVersionState({...app,nativeInstalledRevision:undefined},"1"),"installed");
 assert.equal(nativeVersionState({...app,nativeTargetRevision:"123"},"1"),"up-to-date");
 assert.equal(nativeVersionState({...app,nativeTargetRevision:undefined},"1"),"up-to-date");
 assert.equal(nativeVersionState({...app,version:"2",nativeTargetRevision:undefined},"1"),"installed");
 assert.equal(nativeVersionState({...app,version:"2",nativeTargetRevision:"123"},"1"),"installed");
 assert.equal(nativeVersionState({...app,nativeTargetRevision:"bad"},"1"),"installed");
});

import {historyEntry,normalizeHistory} from "../src/lib/operationHistory.ts";
test("Flatpak and Snap uninstall bind only the current exact revision and preserve it in history",()=>{
 for(const row of [{identity:{manager:"snap",id:"curl",source:"snap",scope:"system"} as const,from:"123",changed:"124"},{identity:{manager:"flatpak",id:"org.example.App",source:"flathub",scope:"user",variant:"x86_64/stable"} as const,from:"a".repeat(64),changed:"b".repeat(64)}]){
  const app:TrackedSource={...source,packageIdentity:row.identity,nativeInstalledRevision:row.from,nativeTargetRevision:row.changed};
  const plan=reviewNativeAction(app,state,"uninstall");assert.equal(plan?.expectedRevision,row.from);assert.equal(plan?.targetRevision,undefined);
  assert.notEqual(reviewNativeAction({...app,nativeInstalledRevision:row.changed},state,"uninstall")?.key,plan?.key);
  assert.equal(reviewNativeAction({...app,nativeInstalledRevision:undefined},state,"uninstall"),undefined);
  const entry=historyEntry(app,"uninstall","reconciliation-required","1");assert.equal(entry.fromRevision,row.from);assert.equal(entry.toRevision,undefined);
  assert.equal(normalizeHistory([entry])[0].fromRevision,row.from);
 }
});
