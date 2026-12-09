import test from "node:test";
import assert from "node:assert/strict";
import {validPackageIdentity,packageUrl,selectedPackages} from "../src/lib/packageIdentity.ts";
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
