import {test} from "node:test";
import assert from "node:assert/strict";
import {packageObservations,trackedAssociation} from "../src/lib/inventoryPackages.ts";
import {packageUrl, type PackageIdentity} from "../src/lib/packageIdentity.ts";
import {detectedOrigin} from "../src/lib/localInventory.ts";
import type {TrackedSource} from "../src/lib/catalog.ts";
const identity:PackageIdentity={manager:"winget",id:"Example.App",scope:"user",source:"winget"};
const row={id:identity.id,scope:identity.scope,source:identity.source,version:"2.0"};
const result={manager:"winget",packages:[row],truncated:false};
const source:TrackedSource={id:"app",repo:"Example.App",url:packageUrl(identity),packageIdentity:identity,version:"",assetName:"",assetUrl:"",checkedAt:"",error:""};
test("complete exact native observations do not infer original installer",()=>{
 const observations=packageObservations(result);
 assert.equal(observations.length,1);assert.equal(detectedOrigin(observations[0]),"unknown");
 assert.deepEqual(trackedAssociation(observations[0],[source]),{kind:"exact",sourceId:"app"});
 assert.deepEqual(trackedAssociation(observations[0],[{...source,packageIdentity:undefined}]),{kind:"none"});
 assert.deepEqual(trackedAssociation(observations[0],[source,{...source,id:"other"}]),{kind:"conflict"});
 assert.deepEqual(trackedAssociation(observations[0],[{...source,packageIdentity:{...identity,scope:"machine"}}]),{kind:"none"});
});
test("partial and ambiguous manager inventories cannot become exact observations",()=>{
 assert.deepEqual(packageObservations({...result,truncated:true}),[]);
 assert.deepEqual(packageObservations({...result,packages:[row,row]}),[]);
 assert.deepEqual(packageObservations({...result,packages:[{...row,version:undefined}]}),[]);
 const separate=packageObservations({...result,packages:[row,{...row,scope:"machine"}]});
 assert.equal(separate.length,2);assert.notEqual(separate[0].nativeId,separate[1].nativeId);
});
