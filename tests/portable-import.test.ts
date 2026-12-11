import test from "node:test";
import assert from "node:assert/strict";
import {releaseReviewKey,verifiedImportFormat,validImportLaunch} from "../src/lib/portableAdoption.ts";
const source={id:"app",url:"https://github.com/a/b",assetName:"App.AppImage",assetUrl:"https://github.com/a/b/releases/download/v1/App.AppImage",version:"1",downloadPath:"/cache/app",sha256:"a".repeat(64),hashVerified:true,releaseCheckSucceeded:true,trackingOnly:true};
test("import only accepts verified compatible assets from unregistered tracking sources",()=>{
 assert.equal(verifiedImportFormat(source,"linux"),".appimage");
 assert.equal(verifiedImportFormat(source,"macos"),null);
 assert.equal(verifiedImportFormat({...source,assetName:"app.tar.gz"},"linux"),".tar.gz");
 assert.equal(verifiedImportFormat({...source,assetName:"app.dmg"},"macos"),".dmg");
 assert.equal(verifiedImportFormat({...source,assetName:"app.zip"},"windows"),".zip");
 for(const patch of [{hashVerified:false},{releaseCheckSucceeded:false},{verificationStatus:"failed"},{sha256:"unverified"},{trackingOnly:false},{portableDirectory:"/apps/app"},{appIdentifier:"app"},{packageIdentity:{id:"app"}},{downloadPath:""},{pinnedVersion:"2"},{skippedVersions:["1"]},{skippedVersion:"1"}])assert.equal(verifiedImportFormat({...source,...patch},"linux"),null);
});
test("import review is bound to the exact release and target",()=>{
 const key=releaseReviewKey(source,"destination");
 for(const patch of [{version:"2"},{assetUrl:"https://other.invalid/app"},{assetName:"another.AppImage"},{sha256:"b".repeat(64)},{downloadPath:"/cache/new"},{hashVerified:false},{verificationStatus:"failed"},{trackingOnly:false},{releaseTag:"tag-1"},{pinnedVersion:"1"},{skippedVersions:["2"]},{privateProvider:"gitlab"}])assert.notEqual(releaseReviewKey({...source,...patch},"destination"),key);
 assert.notEqual(releaseReviewKey(source,"other"),key);
});
test("launch path is package-relative and AppImage needs no override",()=>{
 assert.equal(validImportLaunch(".appimage",""),true);
 assert.equal(validImportLaunch(".appimage","app"),false);
 assert.equal(validImportLaunch(".unknown","app"),false);
 assert.equal(validImportLaunch(".zip","bin/app"),true);
 assert.equal(validImportLaunch(".dmg","Example App.app"),true);
 for(const path of ["","/app","../app","a/../b","a//b","a/./b","a\\b",".updainium-stage/app",".UPDAINIUM-stage/app","app\n","app\u0085"," app"])assert.equal(validImportLaunch(".zip",path),false);
});
