import {test} from "node:test";import assert from "node:assert/strict";
import {eligibleInventoryTarget,verifyObservationPreview,inventoryReviewUrl,linkableObservation,sameObservationReview,nativeBindingConflict} from "./inventoryLink.ts";
import type {LocalEntry} from "./localInventory.ts";
import type {TrackedSource} from "./catalog.ts";
const row:LocalEntry={id:"local-00000000-0000-4000-8000-000000000001",adapter:"windows-registry",nativeId:"Example.App",name:"App",scope:"user:Default",path:"C:/Apps/App.exe",build:"1",observedAt:Date.now()};
const source:TrackedSource={id:"app",repo:"a/b",url:"https://github.com/a/b",version:"2",assetName:"app.exe",assetUrl:"https://example.test/app.exe",checkedAt:"",error:""};
test("inventory review only links eligible ordinary native observations, never store or managed routes",()=>{
 assert.equal(linkableObservation(row,"windows"),true);
 assert.equal(eligibleInventoryTarget(row,source,"windows"),true);
 assert.equal(eligibleInventoryTarget(row,{...source,appIdentifier:"example.app"},"windows"),true);
 assert.equal(eligibleInventoryTarget(row,{...source,appIdentifier:"other"},"windows"),false);
 assert.equal(eligibleInventoryTarget(row,{...source,portableDirectory:"C:/Apps"},"windows"),false);
 assert.equal(linkableObservation({...row,adapter:"windows-msix"},"windows"),false);
 assert.equal(linkableObservation({...row,adapter:"steam"},"windows"),false);
 assert.equal(linkableObservation({...row,build:undefined},"windows"),false);
 assert.equal(linkableObservation(row,"linux"),false);
});
test("stale identity/version cannot be approved and review navigation exposes only IDs",()=>{
 const preview={path:row.path!,identifier:"example.app",version:"1",kind:"registry"};
 assert.equal(verifyObservationPreview(row,preview,"windows"),true);
 assert.equal(verifyObservationPreview(row,{...preview,version:"2"},"windows"),false);
 assert.equal(verifyObservationPreview(row,{...preview,path:"C:/Other/App.exe"},"windows"),false);
 assert.equal(verifyObservationPreview(row,{...preview,identifier:null},"windows"),false);
 assert.equal(verifyObservationPreview(row,{...preview,identifier:"Other"},"windows"),false);
 const url=inventoryReviewUrl(source.id,row.id);assert.equal(url.includes(row.path!),false);assert.equal(url.includes(row.nativeId),false);
 assert.equal(new URL(url,"https://example.test").searchParams.get("reviewObservation"),row.id);
});

test("a forgotten, reclassified or refreshed observation invalidates its review",()=>{
 assert.equal(sameObservationReview(row,{...row}),true);
 assert.equal(sameObservationReview(row,undefined),false);
 assert.equal(sameObservationReview(row,{...row,observedAt:row.observedAt+1}),false);
 assert.equal(sameObservationReview(row,{...row,authorityOverride:"vendor"}),false);
 assert.equal(sameObservationReview(row,{...row,path:"C:/Other/App.exe"}),false);
});

test("native binding uniqueness is checked independently of source and release identity",()=>{
 const bound={...source,id:"other",appIdentifier:"Example.App"};
 assert.equal(nativeBindingConflict([source,bound],source.id,"example.app","windows"),true);
 assert.equal(nativeBindingConflict([source,bound],source.id,"example.app","macos"),false);
 assert.equal(nativeBindingConflict([source,bound],source.id,"Example.App","macos"),true);
 assert.equal(nativeBindingConflict([source,bound],bound.id,"Example.App","windows"),false);
 assert.equal(nativeBindingConflict([source,bound],source.id,undefined,"windows"),false);
});

import {sameInstallationReview,reviewedInstalledVersion} from "./installationLink.ts";
test("tracking-only confirmation preserves the reviewed path kind and observed version",()=>{
 const preview={path:"/Applications/App.app",kind:"directory",identifier:null,version:"2.0",reason:"Native identity is not unique"};
 assert.equal(reviewedInstalledVersion(preview,"ignored"),"2.0");
 assert.equal(reviewedInstalledVersion({...preview,version:null}," 1.0 "),"1.0");
 assert.equal(sameInstallationReview(preview,{...preview}),true);
 for(const changed of [{...preview,kind:"file"},{...preview,reason:null},{...preview,identifier:"other"},{...preview,version:"2.1"}])assert.equal(sameInstallationReview(preview,changed),false);
});
