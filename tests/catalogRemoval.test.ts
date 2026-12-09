import {test} from "node:test";
import assert from "node:assert/strict";
import {createDefaultSettings,removeTrackedSource,saveTrackedSource} from "../src/lib/settingsModel.ts";
import type {TrackedSource} from "../src/lib/catalog.ts";
test("catalog removal preserves history and atomically prunes the removed application's preferences",()=>{
const app=(id:string)=>({id,repo:"owner/"+id,url:"https://github.com/owner/"+id,version:"",assetName:"",assetUrl:"",checkedAt:"",error:""} as TrackedSource);
const a=app("a"),b=app("b");
const current={...createDefaultSettings(),sources:[a,b],operationHistory:[],plugins:{pinned:["a","b"],favorites:["a"],libraryOrganization:{categories:["Tools"],assignments:{a:["Tools"],b:["Tools"]},tags:{a:["old"],b:["keep"]}},updateChecks:{apps:{a:{interval:60},b:{interval:120}},attempts:{a:1,b:2},notified:{a:"1",b:"2"}},unrelated:{value:true}}};
const next=removeTrackedSource(current,"a",a.url);
assert.deepEqual(next.sources,[b]);assert.deepEqual(next.plugins.pinned,["b"]);assert.deepEqual(next.plugins.favorites,[]);
assert.deepEqual(next.plugins.updateChecks,{apps:{b:{interval:120}},attempts:{b:2},notified:{b:"2"}});
assert.deepEqual(next.plugins.unrelated,{value:true});assert.equal(next.operationHistory,current.operationHistory);
assert.equal(current.sources.length,2);assert.throws(()=>removeTrackedSource(current,"a",b.url));
});

test("catalog save refuses stale edits, duplicate repositories and accidental replacement",()=>{const source={id:"a",repo:"github.com/owner/app",url:"https://github.com/owner/app",version:"",assetName:"",assetUrl:"",checkedAt:"",error:""} as TrackedSource;const empty=createDefaultSettings();const added=saveTrackedSource(empty,source);assert.deepEqual(added.sources,[source]);assert.equal(empty.sources.length,0);assert.throws(()=>saveTrackedSource(added,source));assert.throws(()=>saveTrackedSource(added,{...source,id:"b",url:source.url.toUpperCase()}));assert.throws(()=>saveTrackedSource(added,{...source,repo:"other"},"https://github.com/owner/old"));const updated=saveTrackedSource(added,{...source,repo:"updated"},source.url);assert.equal(updated.sources[0].repo,"updated");assert.equal(added.sources[0].repo,source.repo);});
