import test from "node:test";
import assert from "node:assert/strict";
import {validPackageIdentity,packageUrl,selectedPackages,validPackageOptions} from "../src/lib/packageIdentity.ts";
import {parseBackup,createBackup} from "../src/lib/backup.ts";
const p={manager:"flatpak",source:"flathub",scope:"user",id:"app/org.foo.App/x86_64/stable"};
test("package identity includes scope and origin and rejects credentials",()=>{
 assert.ok(validPackageIdentity(p));assert.notEqual(packageUrl(p),packageUrl({...p,scope:"system"}));assert.notEqual(packageUrl(p),packageUrl({...p,source:"other"}));
 for(const id of ["-x","foo bar","https://example.com/a","../foo","foo?token=x"])assert.equal(validPackageIdentity({...p,id}),false);
});
test("selective import skips existing records and duplicates",()=>{const row={identity:p,version:"1"};assert.equal(selectedPackages([row,row],new Set([packageUrl(p)]),new Set()).length,1);assert.equal(selectedPackages([row],new Set([packageUrl(p)]),new Set([packageUrl(p)])).length,0);});
test("backup preserves package identity but not local manager permission",()=>{
 const source={id:"p",repo:"flatpak/foo",url:packageUrl(p),package:p,version:"1",assetName:"",assetUrl:"",checkedAt:"",error:""};
 const backup=createBackup({sources:[source],backgroundEnabled:false,plugins:{packageManagers:{enabled:["flatpak"]}}},false);
 assert.deepEqual(backup.sources[0].package,p);assert.equal(backup.settings.plugins?.packageManagers,undefined);
 assert.throws(()=>parseBackup(JSON.stringify({...backup,sources:[{...backup.sources[0],url:"https://github.com/x/y"}]})));
});

import {packageMatches,canReplaceTracking} from "../src/lib/packageMatches.ts";
test("matching names are not ownership and the same exact installed dpkg identity can switch tracking",()=>{
 const id={manager:"apt",source:"dpkg",scope:"system",id:"foo"};
 const direct={id:"a",repo:"owner/foo",url:"https://github.com/owner/foo",appIdentifier:"foo"};
 assert.equal(packageMatches(id,[direct])[0].kind,"possible");
 assert.equal(canReplaceTracking(direct,id,"linux","1","1"),true);
 assert.equal(canReplaceTracking({...direct,installedVersionSource:"manual"},id,"linux","1","1"),false);
 assert.equal(canReplaceTracking({...direct,managedPortable:true},id,"linux","1","1"),false);
 assert.equal(canReplaceTracking(direct,id,"linux","1","2"),false);
 assert.equal(canReplaceTracking(direct,{...id,scope:"user"},"linux","1","1"),false);
});
test("WinGet options are validated and local directory is not backed up",()=>{
 const identity={manager:"winget",source:"winget",scope:"user",id:"Vendor.App"};
 const packageOptions={architecture:"x64",version:"1.2.3",location:"C:\\Apps\\Example"};
 assert.equal(validPackageOptions(packageOptions,identity),true);
 assert.equal(validPackageOptions({...packageOptions,location:"C:\\Apps/../Other"},identity),false);
 assert.equal(validPackageOptions({...packageOptions,version:"--force"},identity),false);
 const backup=createBackup({sources:[{id:"w",repo:"winget/Vendor.App",url:packageUrl(identity),package:identity,packageOptions}],backgroundEnabled:false},false);
 assert.deepEqual(backup.sources[0].packageOptions,{architecture:"x64",version:"1.2.3"});
});

import {nativePolicyBlocked,externalStatusFor} from "../src/lib/externalStatus.ts";
import {validManagerId} from "../src/lib/packageIdentity.ts";
test("skip is exact and new candidates remain visible",()=>{
 const source={package:{manager:"apt",source:"dpkg",scope:"system",id:"foo"},skippedVersions:["2"]};
 assert.equal(nativePolicyBlocked(source,"2"),true);
 assert.equal(nativePolicyBlocked(source,"3",true),false);
 assert.equal(nativePolicyBlocked(source,null),true);
 assert.equal(nativePolicyBlocked({...source,pinnedVersion:"1"},"3"),true);
 assert.equal(externalStatusFor(source,10,"1",11,{state:"available",installedVersion:"1",candidateVersion:"3"}).updateState,"update-available");
 assert.equal(externalStatusFor(source,10,"1",11,{state:"available",installedVersion:"1",candidateVersion:"2"}).updateState,"unknown");
});
test("external adapter IDs are namespaced and cannot use built-in identity aliases",()=>{
 assert.equal(validManagerId("ext-example"),true);
 assert.equal(validManagerId("ext-../foo"),false);
 assert.equal(validManagerId("ext-A"),false);
 assert.equal(validManagerId("example"),false);
});

test("Windows package duplicate identities ignore casing but retain scope and source",async()=>{
 const {packageIdentityKey,packageUrlKey}=await import("../src/lib/packageIdentity.ts");
 const {parseSettings}=await import("../src/lib/settingsModel.ts");
 const upper={manager:"winget",source:"winget",scope:"user",id:"Vendor.App"};
 const lower={...upper,id:"vendor.app"};
 assert.equal(packageIdentityKey(upper),packageIdentityKey(lower));
 assert.equal(packageUrlKey(packageUrl(upper)),packageIdentityKey(lower));
 assert.notEqual(packageIdentityKey({...lower,scope:"system"}),packageIdentityKey(upper));
 assert.equal(selectedPackages([{identity:lower,version:"2"}],new Set([packageUrl(lower)]),new Set([packageUrl(upper)])).length,0);
 const src=(identity,id)=>({id,repo:identity.id,url:packageUrl(identity),package:identity,version:"",assetName:"",assetUrl:"",checkedAt:"",error:""});
 assert.throws(()=>parseSettings({sources:[src(upper,"a"),src(lower,"b")]}));
 assert.throws(()=>createBackup({sources:[src(upper,"a"),src(lower,"b")],backgroundEnabled:false},false));
 assert.equal(packageMatches(lower,[src(upper,"a")])[0].kind,"exact");
});
test("migration never silently discards custom launch or version policies",async()=>{
 const {canRequestTrackingMigration}=await import("../src/lib/packageMatches.ts");
 const source={id:"direct",repo:"example/app",appIdentifier:"example"};
 const identity={manager:"dnf",source:"rpmdb",scope:"system",id:"example.x86_64"};
 assert.equal(canRequestTrackingMigration(source,identity,"linux"),true);
 for(const fields of [{launchArguments:"--custom"},{launchEnvironment:"A=B"},{pinnedVersion:"1"},{skippedVersions:["2"]}])assert.equal(canRequestTrackingMigration({...source,...fields},identity,"linux"),false);
});

// Search choices must not discard an alternative installation scope.
test("native search scopes stay independent",async()=>{
  const {importScopes}=await import("../src/lib/packageIdentity.ts");
  const p={manager:"scoop",source:"main",scope:"user",id:"git"};
  assert.deepEqual(importScopes(p,true),["user","system"]);
  assert.deepEqual(importScopes(p,false),["user"]);
  assert.deepEqual(importScopes({...p,manager:"msstore",scope:"unknown"},true),["unknown","user"]);
});

test("Chocolatey search explicitly targets local inventory, never fabricated historical provenance",async()=>{
 const {importTarget}=await import("../src/lib/packageIdentity.ts");
 const remote={manager:"chocolatey",source:"community",scope:"system",id:"example"};
 assert.equal(importTarget(remote,false).source,"community");
 assert.equal(importTarget(remote,true).source,"local");
 assert.equal(remote.source,"community");
 assert.deepEqual(importTarget({...remote,manager:"winget"},true),{...remote,manager:"winget"});
});

test("native tracking refinement needs same manager and actual installation slot",async()=>{
 const {compatibleNativeMigration}=await import("../src/lib/packageMatches.ts");
 const p={manager:"winget",source:"winget",scope:"unknown",id:"Vendor.App"};
 assert.equal(compatibleNativeMigration(p,{...p,scope:"user",id:"vendor.app"}),true);
 assert.equal(compatibleNativeMigration(p,{...p,scope:"user",source:"other"}),false);
 assert.equal(compatibleNativeMigration({...p,scope:"user"},{...p,scope:"system"}),false);
 const rpm={manager:"dnf",source:"rpmdb",scope:"system",id:"example.x86_64"};
 assert.equal(compatibleNativeMigration(rpm,{...rpm,source:"repo:updates"}),true);
 assert.equal(compatibleNativeMigration({...rpm,source:"repo:updates"},{...rpm,source:"repo:other"}),false);
});
