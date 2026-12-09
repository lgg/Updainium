import {test} from "node:test";
import assert from "node:assert/strict";
import {identityFromRow,packageUrl,validPackageSource,installedPackageVersion,packageIdentity} from "../src/lib/packageIdentity.ts";
import {createBackup} from "../src/lib/backup.ts";
test("native identity distinguishes scopes and refuses ambiguous or injected rows",()=>{
const a=identityFromRow("flatpak",{id:"org.example.App",source:"flathub",scope:"user"})!;
const b={...a,scope:"system"};
assert.notEqual(packageUrl(a),packageUrl(b));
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
