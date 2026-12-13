import {test} from "node:test";import assert from "node:assert/strict";import {previewNativeMigration,migrationTargetVersion,migrationSourceSignature} from "../src/lib/nativeMigration.ts";import {validNativeOptions} from "../src/lib/packageIdentity.ts";
const source={id:"app",repo:"a/b",url:"https://github.com/a/b",appIdentifier:"A.B",version:"2",assetName:"a.exe",assetUrl:"https://github.com/a/b/releases/a.exe",checkedAt:"",error:"",launchEnvironment:"SECRET=value"};const target={manager:"winget",id:"A.B",source:"winget",scope:"user"} as const;
const inventory={manager:"winget",packages:[{id:"A.B",source:"winget",scope:"user",version:"1"}],truncated:false};
test("source switch keeps library identity and clears incompatible direct execution data",()=>{const p=previewNativeMigration(source,target,"1","1",[source],inventory);assert.equal(p.replacement.id,"app");assert.equal(p.replacement.assetUrl,"");assert.equal(p.replacement.launchEnvironment,undefined);assert.equal(p.replacement.appIdentifier,undefined);assert.throws(()=>previewNativeMigration(source,target,"1","2",[source],inventory));assert.throws(()=>previewNativeMigration({...source,portableDirectory:"C:/app"},target,"1","1",[],inventory));assert.throws(()=>previewNativeMigration(source,target,"1","1",[{...p.replacement,id:"other"}],inventory));});
test("native options reject arbitrary command arguments and unsupported managers",()=>{assert.equal(validNativeOptions({architecture:"arm64",interactive:true},target),true);assert.equal(validNativeOptions({architecture:"--force"},target),false);assert.equal(validNativeOptions({args:["--force"]},target),false);assert.equal(validNativeOptions({interactive:true},{...target,manager:"msstore"}),false);});
test("source switch cannot create a case-equivalent native duplicate",()=>{const preview=previewNativeMigration(source,target,"1","1",[source],inventory);const existing={...preview.replacement,id:"other",packageIdentity:{...target,id:"a.b"},url:"pkg://winget/a.b?source=winget&scope=user"};assert.throws(()=>previewNativeMigration(source,target,"1","1",[existing],inventory));});
test("source switch requires positive ownership evidence, a complete inventory and a unique scope",()=>{
  assert.equal(migrationTargetVersion(source,target,inventory),"1");
  assert.throws(()=>migrationTargetVersion({...source,appIdentifier:"Unrelated.App"},target,inventory));
  assert.throws(()=>migrationTargetVersion(source,target,{...inventory,truncated:true}));
  assert.throws(()=>migrationTargetVersion(source,target,{...inventory,packages:[...inventory.packages,{...inventory.packages[0],scope:"machine"}]}));
  assert.throws(()=>migrationTargetVersion(source,target,{...inventory,packages:[]}));
  assert.throws(()=>migrationTargetVersion(source,{manager:"snap",id:"example",scope:"system",source:"snap"},{manager:"snap",packages:[],truncated:false}));
});
test("Debian migration rejects ambiguous unqualified architectures",()=>{
  const id={manager:"apt",id:"curl:amd64",scope:"system",source:"apt"} as const;
  const rows={manager:"apt",packages:[{id:id.id,source:id.source,scope:id.scope,version:"8.0"},{id:"curl:i386",source:id.source,scope:id.scope,version:"8.0"}],truncated:false};
  assert.throws(()=>migrationTargetVersion({...source,appIdentifier:"curl"},id,rows));
  assert.equal(migrationTargetVersion({...source,appIdentifier:"curl:amd64"},id,rows),"8.0");
});
test("migration confirmation becomes stale when a local execution or version policy changes",()=>{
  for(const changed of [{launchEnvironment:"OTHER=1"},{privateProvider:"github" as const},{pinnedVersion:"1"},{assetPattern:"other"}])assert.notEqual(migrationSourceSignature({...source,...changed}),migrationSourceSignature(source));
});

test("migration review binds tracking-only state and installer path",()=>{assert.notEqual(migrationSourceSignature(source),migrationSourceSignature({...source,trackingOnly:true}));assert.notEqual(migrationSourceSignature(source),migrationSourceSignature({...source,installerDirectory:"C:/Other"}));});

test("RPM migration requires the exact package architecture and complete EVR",()=>{
  const id={manager:"dnf",id:"curl.x86_64",scope:"system",source:"rpm"} as const;
  const rows={manager:"dnf",packages:[{...id,version:"2:8.0-1.fc43"},{...id,id:"curl.i686",version:"2:8.0-1.fc43"}],truncated:false};
  assert.throws(()=>migrationTargetVersion({...source,appIdentifier:"curl"},id,rows));
  const app={...source,appIdentifier:"curl.x86_64"};
  assert.equal(migrationTargetVersion(app,id,rows),"2:8.0-1.fc43");
  assert.throws(()=>previewNativeMigration(app,id,"8.0","2:8.0-1.fc43",[],rows));
  assert.equal(previewNativeMigration(app,id,"2:8.0-1.fc43","2:8.0-1.fc43",[],rows).replacement.packageIdentity?.id,id.id);
  assert.throws(()=>migrationTargetVersion(app,id,{...rows,packages:[...rows.packages,rows.packages[0]]}));
});

test("source switch never silently discards incompatible version policies",()=>{
 assert.throws(()=>previewNativeMigration({...source,pinnedVersion:"v1"},target,"1","1",[],inventory));
 assert.throws(()=>previewNativeMigration({...source,skippedVersions:["v2"]},target,"1","1",[],inventory));
 const preview=previewNativeMigration({...source,pinnedVersion:"1",skippedVersions:["1"]},target,"1","1",[],inventory);
 assert.equal(preview.replacement.pinnedVersion,"1");assert.deepEqual(preview.replacement.skippedVersions,["1"]);
});

test("migration cannot discard malformed policy or ambiguous architecture evidence",()=>{
 for(const patch of [{pinnedVersion:""},{skippedVersions:["1","1"]}]){
   assert.throws(()=>previewNativeMigration({...source,...patch},target,"1","1",[],inventory));
 }
 const id={manager:"apt",id:"curl:amd64",scope:"system",source:"apt"} as const;
 const rows={manager:"apt",truncated:false,packages:[{...id,version:"8"},{id:"curl:i386",source:"apt",version:"8"}]};
 assert.throws(()=>migrationTargetVersion({...source,appIdentifier:"curl"},id,rows));
 assert.equal(migrationTargetVersion({...source,appIdentifier:id.id},id,rows),"8");
 assert.throws(()=>migrationTargetVersion(source,target,{...inventory,packages:[{...inventory.packages[0],version:"1\n2"}]}));
 assert.notEqual(migrationSourceSignature(source),migrationSourceSignature({...source,installationOrigin:"manual"}));
});


test("private repository tracking cannot silently switch to a native source",()=>{
 const privateSource={...source,privateProvider:"github" as const};
 assert.throws(()=>migrationTargetVersion(privateSource,target,inventory));
 assert.throws(()=>previewNativeMigration(privateSource,target,"1","1",[],inventory));
});
test("native tracking switch preserves private catalog provenance and binds it to review",()=>{
 const privateOrigin={...source,privateCatalogOrigin:true as const};
 const preview=previewNativeMigration(privateOrigin,target,"1","1",[],inventory);
 assert.equal(preview.replacement.privateCatalogOrigin,true);
 assert.equal(previewNativeMigration(source,target,"1","1",[],inventory).replacement.privateCatalogOrigin,undefined);
 assert.notEqual(migrationSourceSignature(privateOrigin),migrationSourceSignature(source));
});

test("manual installed-version override cannot be silently replaced by native tracking",()=>{
 const manual={...source,installedVersionSource:"manual" as const,lastKnownInstalledVersion:"1"};
 assert.throws(()=>migrationTargetVersion(manual,target,inventory));
 assert.throws(()=>previewNativeMigration(manual,target,"1","1",[],inventory));
 assert.notEqual(migrationSourceSignature(manual),migrationSourceSignature(source));
 assert.equal(previewNativeMigration({...source,installedVersionSource:"detected"},target,"1","1",[],inventory).installed,"1");
});

test("tracking-only restrictions cannot be upgraded into native operation authority by migration",()=>{
 const restricted={...source,trackingOnly:true};
 assert.throws(()=>migrationTargetVersion(restricted,target,inventory));
 assert.throws(()=>previewNativeMigration(restricted,target,"1","1",[],inventory));
});
