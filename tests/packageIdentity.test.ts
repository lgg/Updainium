import {test} from "node:test";
import assert from "node:assert/strict";
import {identityFromRow,packageUrl,validPackageSource,installedPackageVersion,nativeUpdateVersion,packageIdentity,nativeActionSupported,validNativeOptions} from "../src/lib/packageIdentity.ts";
import {createBackup} from "../src/lib/backup.ts";
test("native identity distinguishes scopes and refuses ambiguous or injected rows",()=>{
const a=identityFromRow("flatpak",{id:"org.example.App",source:"flathub",scope:"user",variant:"x86_64/stable"})!;
const b={...a,scope:"system"};
assert.notEqual(packageUrl(a),packageUrl(b));
assert.notEqual(packageUrl(a),packageUrl({...a,variant:"x86_64/beta"}));
assert.equal(packageIdentity({...a,id:"--help"}),undefined);
assert.equal(identityFromRow("flatpak",{id:"org.example.App",source:"flathub"}),undefined);
const source={id:"app-1",repo:"flatpak/org.example.App",url:packageUrl(a),packageIdentity:a,version:"",assetName:"",assetUrl:"",checkedAt:"",error:""};
assert.equal(validPackageSource(source),true);
assert.equal(validPackageSource({...source,privateProvider:"github"}),false);
assert.equal(validPackageSource({...source,url:packageUrl(b)}),false);
assert.deepEqual(createBackup({sources:[source],backgroundEnabled:false}).sources[0].packageIdentity,a);
assert.equal(installedPackageVersion({manager:"flatpak",packages:[{...b,version:"2"}],truncated:false},a),null);
assert.equal(installedPackageVersion({manager:"flatpak",packages:[],truncated:true},a),undefined);
});

test("native update inventory must not infer absence from partial results",()=>{
const id=identityFromRow("apt",{id:"curl:amd64",scope:"system",source:"apt"})!;
assert.equal(nativeUpdateVersion({manager:"apt",packages:[{id:id.id,source:id.source,scope:id.scope,version:"1:8.0-2"}],truncated:true},id),"1:8.0-2");
assert.equal(nativeUpdateVersion({manager:"apt",packages:[],truncated:true},id),undefined);
assert.equal(nativeUpdateVersion({manager:"apt",packages:[],truncated:false},id),null);
});

test("native install options and actions stay manager-specific",()=>{
const apt=identityFromRow("apt",{id:"curl:amd64",scope:"system",source:"apt"})!;
assert.equal(nativeActionSupported(apt,"install"),true);assert.equal(nativeActionSupported(apt,"uninstall"),true);assert.equal(nativeActionSupported(apt,"update"),true);
const snap=identityFromRow("snap",{id:"hello-world",scope:"system",source:"snap"})!;
assert.equal(nativeActionSupported(snap,"install"),true);assert.equal(validNativeOptions({channel:"latest/beta"},snap),true);assert.equal(validNativeOptions({channel:"latest/--devmode"},snap),false);assert.equal(validNativeOptions({interactive:true},snap),false);
const winget=identityFromRow("winget",{id:"Vendor.App",scope:"user",source:"winget"})!;
assert.equal(validNativeOptions({installVersion:"1.2.3"},winget),true);assert.equal(validNativeOptions({installVersion:"--force"},winget),false);assert.equal(validNativeOptions({channel:"latest/beta"},winget),false);
});

import {nativeLocationValid} from "../src/lib/packageIdentity.ts";
test("WinGet locations are local drive paths, not command lines, device names or UNC paths",()=>{assert.equal(nativeLocationValid(String.raw`C:\Apps\Example Folder`),true);for(const path of ["C:\\","C:\\..\\Other","C:\\Apps\\CON","\\\\server\\share","C:\\Apps\\name:stream","C:\\Apps\\trail.","C:\\Apps\\COM1 .txt"])assert.equal(nativeLocationValid(path),false,path);});

test("RPM and native removal capabilities are scoped",()=>{const dnf=identityFromRow("dnf",{id:"curl.x86_64",scope:"system",source:"rpm"})!;assert.equal(nativeActionSupported(dnf,"update"),true);assert.equal(nativeActionSupported(dnf,"install"),true);assert.equal(identityFromRow("dnf",{id:"curl",scope:"system",source:"rpm"}),undefined);const pacman=identityFromRow("pacman",{id:"curl",scope:"system",source:"pacman"})!;assert.equal(nativeActionSupported(pacman,"update"),false);assert.equal(nativeActionSupported(pacman,"uninstall"),true);const scoop=identityFromRow("scoop",{id:"curl",scope:"user",source:"main"})!;assert.equal(nativeActionSupported(scoop,"install"),true);assert.equal(nativeActionSupported({...scoop,scope:"machine"},"install"),true);});

test("native identities reject paths, remote URLs and incomplete qualified names",()=>{
assert.equal(packageIdentity({manager:"winget",id:"Vendor:App",source:"winget",scope:"user"}),undefined);
assert.equal(packageIdentity({manager:"scoop",id:"main/curl",source:"main",scope:"user"}),undefined);
assert.equal(packageIdentity({manager:"homebrew",id:"owner//formula",source:"formula",scope:"prefix"}),undefined);
assert.equal(packageIdentity({manager:"flatpak",id:"org.example.App",source:"https:",scope:"user",variant:"x86_64/stable"}),undefined);
assert.ok(packageIdentity({manager:"homebrew",id:"homebrew/core/python@3.12",source:"formula",scope:"prefix"}));
assert.ok(packageIdentity({manager:"flatpak",id:"org.example.App",source:"flathub",scope:"user",variant:"x86_64/stable"}));
});

import {packageIdentityKey,packageUrlKey,packageDuplicateMatches,uniqueInventoryIdentities,toggleInventorySelection} from "../src/lib/packageIdentity.ts";
test("Windows identities compare case-insensitively without merging separate scopes",()=>{const a=packageIdentity({manager:"winget",id:"Vendor.App",source:"winget",scope:"user"})!;const b={...a,id:"vendor.app"};assert.equal(packageIdentityKey(a),packageIdentityKey(b));assert.equal(packageUrlKey(packageUrl(a)),packageIdentityKey(b));assert.notEqual(packageIdentityKey(a),packageIdentityKey({...b,scope:"machine"}));assert.equal(installedPackageVersion({manager:"winget",packages:[{...b,version:"2"}],truncated:false},a),"2");assert.throws(()=>installedPackageVersion({manager:"winget",packages:[{...a,version:"2"},{...b,version:"2"}],truncated:false},a));const matches=packageDuplicateMatches([{repo:"same",packageIdentity:b},{repo:"other",packageIdentity:{...b,scope:"machine"}},{repo:"vendor/app"}],a);assert.deepEqual(matches.map(x=>x.kind),["exact-package","different-scope-or-source","name-only"]);});
test("selection remains stable across pages and excludes ambiguous inventory rows",()=>{const result={manager:"winget",truncated:false,packages:[{id:"Vendor.App",source:"winget",scope:"user",version:"1"},{id:"vendor.app",source:"winget",scope:"user",version:"1"},{id:"Vendor.App",source:"winget",scope:"machine",version:"1"},{id:"Vendor.Other",source:"winget",scope:"user"}]};assert.deepEqual(uniqueInventoryIdentities(result).map(x=>x.scope),["machine"]);assert.deepEqual(toggleInventorySelection(["page1"],"page2",true),["page1","page2"]);assert.deepEqual(toggleInventorySelection(["page1","page2"],"page2",false),["page1"]);assert.deepEqual(toggleInventorySelection(["page1"],"page2",true,true),["page2"]);});

import identityFixtures from "./fixtures/native-identities.json" with {type:"json"};
test("shared native identity fixtures agree with the backend contract",()=>{for(const entry of identityFixtures)assert.equal(!!packageIdentity(entry.identity),entry.valid,JSON.stringify(entry.identity));});
test("Store operations are confined to verified user-scope packages",()=>{const identity=packageIdentity({manager:"msstore",id:"9WZDNCRFJ3Q8",source:"msstore",scope:"user"})!;for(const kind of ["install","update","uninstall"] as const){assert.equal(nativeActionSupported(identity,kind),true);assert.equal(nativeActionSupported({...identity,scope:"machine"},kind),false);}assert.equal(validNativeOptions({interactive:true},identity),false);});

test("foreign Arch packages can be tracked without claiming AUR provenance or mutation support",()=>{
  const foreign=packageIdentity({manager:"aur",id:"example-git",source:"foreign",scope:"system"})!;
  assert.ok(foreign);assert.equal(packageIdentity({...foreign,source:"aur"}),undefined);
  for(const kind of ["install","update","uninstall"] as const)assert.equal(nativeActionSupported(foreign,kind),false);
  assert.equal(installedPackageVersion({manager:"aur",packages:[{id:foreign.id,source:"foreign",scope:"system",version:"1"}],truncated:false},foreign),"1");
  assert.equal(nativeUpdateVersion({manager:"aur",packages:[],truncated:true},foreign),undefined);
});

import {nativeInstallAllowed} from "../src/lib/packageIdentity.ts";
test("initial native installs cannot bypass a portable pin or skipped versions",()=>{
  assert.equal(nativeInstallAllowed({}),true);
  assert.equal(nativeInstallAllowed({pinnedVersion:"1.0"}),false);
  assert.equal(nativeInstallAllowed({pinnedVersion:"1.0",nativeOptions:{installVersion:"1.0"}}),true);
  assert.equal(nativeInstallAllowed({pinnedVersion:"1.0",nativeOptions:{installVersion:"2.0"}}),false);
  assert.equal(nativeInstallAllowed({skippedVersions:["2.0"]}),false);
  assert.equal(nativeInstallAllowed({skippedVersions:["2.0"],nativeOptions:{installVersion:"2.0"}}),false);
  assert.equal(nativeInstallAllowed({skippedVersion:"2.0",nativeOptions:{installVersion:"3.0"}}),true);
});

import {nativeMutationReady} from "../src/lib/packageIdentity.ts";
test("partial native inventory can inform tracking but never authorize a mutation",()=>{
  for(const kind of ["install","update","uninstall"] as const)assert.equal(nativeMutationReady(kind,false,true),false);
  assert.equal(nativeMutationReady("update",true,false),false);
  assert.equal(nativeMutationReady("update",true,true),true);
  assert.equal(nativeMutationReady("install",true,false),true);
  assert.equal(nativeMutationReady("uninstall",true,false),true);
});

import {nativeVersionState,nativeVersionBlocked} from "../src/lib/packageIdentity.ts";
test("native update status preserves opaque version identity, absence and unknown states",()=>{const source={version:"1:8.0-2",releaseCheckSucceeded:true};assert.equal(nativeVersionState(source,null),"not-installed");assert.equal(nativeVersionState(source,undefined),"unknown");assert.equal(nativeVersionState({...source,releaseCheckSucceeded:false},"1:8.0-1"),"installed");assert.equal(nativeVersionState(source,"1:8.0-2"),"up-to-date");assert.equal(nativeVersionState(source,"1:8.0-1"),"update-available");assert.equal(nativeVersionState({...source,pinnedVersion:"1:8.0-1"},"1:8.0-1"),"blocked");assert.equal(nativeVersionBlocked({...source,skippedVersion:"8.0-2"},source.version),false);assert.equal(nativeVersionBlocked({...source,skippedVersion:source.version},source.version),true);});

 test("native ownership conflicts are not reported as absence",()=>{
  const examples=[
    {manager:"scoop",id:"git",source:"main",scope:"user"},
    {manager:"flatpak",id:"org.example.App",source:"flathub",scope:"user",variant:"x86_64/stable"},
    {manager:"homebrew",id:"homebrew/core/git",source:"formula",scope:"prefix"},
  ];
  const conflicting=[
    {id:"Git",source:"main",scope:"machine",version:"1"},
    {id:"org.example.App",source:"other",scope:"user",variant:"x86_64/stable",version:"1"},
    {id:"other/tools/git",source:"formula",scope:"prefix",version:"1"},
  ];
  for(const [index,input] of examples.entries()){
    const identity=packageIdentity(input)!;
    assert.ok(identity);
    assert.throws(()=>installedPackageVersion({manager:identity.manager,packages:[conflicting[index]],truncated:false},identity),/ownership/);
    assert.equal(installedPackageVersion({manager:identity.manager,packages:[],truncated:false},identity),null);
  }
});

test("native import previews exclude conflicting ownership and keep independent scopes",()=>{
  const rows=[{id:"Git",source:"main",scope:"user",version:"1"},{id:"git",source:"main",scope:"machine",version:"1"},{id:"curl",source:"main",scope:"user",version:"2"}];
  assert.deepEqual(uniqueInventoryIdentities({manager:"scoop",packages:rows,truncated:false}).map(id=>id.id),["curl"]);
  const flatpak=[{id:"org.example.App",source:"flathub",scope:"user",variant:"x86_64/stable",version:"1"},{id:"org.example.App",source:"other",scope:"user",variant:"x86_64/stable",version:"1"},{id:"org.example.App",source:"flathub",scope:"system",variant:"x86_64/stable",version:"1"}];
  assert.deepEqual(uniqueInventoryIdentities({manager:"flatpak",packages:flatpak,truncated:false}).map(id=>id.scope),["system"]);
});

test("native bulk and pseudo selectors remain read-only",()=>{
 for(const [manager,source,scope,ids] of [["macports","macports","prefix",["all","CURRENT","installed","outdated","leaves","and","macports"]],["chocolatey","local","prefix",["all","ALL","chocolatey"]]] as const){
  for(const id of ids){const identity=packageIdentity({manager,id,source,scope})!;assert.ok(identity);assert.equal(nativeActionSupported(identity,"update"),false);assert.equal(nativeActionSupported(identity,"uninstall"),false);}
 }
});

test("Chocolatey file-like names cannot become mutation targets",()=>{
 for(const id of ["packages.config","foo.NUPKG","foo.nuspec"]){
  const p=packageIdentity({manager:"chocolatey",id,source:"local",scope:"prefix"})!;
  assert.ok(p);
  for(const kind of ["install","update","uninstall"] as const)assert.equal(nativeActionSupported(p,kind),false);
 }
});

test("RPM mutations protect core package names and require exact epoch versions",()=>{
 const id=packageIdentity({manager:"dnf",id:"curl.x86_64",source:"rpm",scope:"system"})!;
 assert.equal(nativeActionSupported(id,"uninstall"),true);
 for(const name of ["kernel-core","dnf5","rpm-libs","glibc","systemd-udev","grub2-common","sudo"])for(const kind of ["install","update","uninstall"] as const)assert.equal(nativeActionSupported({...id,id:name+".x86_64"},kind),false);
 assert.equal(validNativeOptions({installVersion:"0:1.2-3"},id),true);
 assert.equal(validNativeOptions({installVersion:"1.2"},id),false);
 assert.equal(validNativeOptions({installVersion:"1:--bad"},id),false);
});

test("RPM repository preference is exact and device-specific",()=>{
 const id=packageIdentity({manager:"dnf",id:"curl.x86_64",source:"rpm",scope:"system"})!;
 assert.equal(validNativeOptions({rpmRepository:"updates"},id),true);
 for(const value of ["*","--repo","a,b","https://example.com","@System",""])assert.equal(validNativeOptions({rpmRepository:value},id),false);
 assert.equal(validNativeOptions({rpmRepository:"updates"},{manager:"apt",id:"curl:amd64",source:"apt",scope:"system"}),false);
});

test("incomplete same-ID observations block absence and import while exact separate scopes remain distinct",()=>{
 const id=packageIdentity({manager:"winget",id:"Vendor.App",source:"winget",scope:"user"})!;
 const row={...id,version:"2"};
 const unknown={id:"vendor.app",source:"winget",version:"2"};
 const result={manager:"winget",truncated:false,packages:[row,unknown]};
 assert.throws(()=>installedPackageVersion(result,id),/ownership/);
 assert.deepEqual(uniqueInventoryIdentities(result),[]);
 assert.deepEqual(uniqueInventoryIdentities({...result,packages:[row],truncated:true}),[]);
 assert.deepEqual(uniqueInventoryIdentities({...result,packages:[{...row,version:"bad\nversion"}]}),[]);
 assert.equal(installedPackageVersion({...result,packages:[{...row,scope:"machine"}]},id),null);
 assert.equal(validPackageSource({repo:"winget/Vendor.App",url:packageUrl(id),packageIdentity:id,installerDirectory:"C:/App"}),false);
});

test("invalid observed version text cannot become an update status",()=>{
 for(const installed of ["1\n2"," ", "1\ud800"])assert.equal(nativeVersionState({version:"2",releaseCheckSucceeded:true},installed),"unknown");
 assert.equal(nativeVersionState({version:"2\n3",releaseCheckSucceeded:true},"1"),"installed");
 assert.equal(nativeMutationReady("update","true" as unknown as boolean,true),false);
});
