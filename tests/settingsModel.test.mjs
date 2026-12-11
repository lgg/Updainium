import test from "node:test";
import assert from "node:assert/strict";
import { parseSettings } from "../src/lib/settingsModel.ts";

const source = {id:"a",repo:"a/b",url:"https://github.com/a/b",version:"",assetName:"",assetUrl:"",checkedAt:"",error:""};
test("settings reject malformed catalogs rather than silently dropping entries", () => {
  for (const value of [{}, {sources:null}, {sources:[source,null]}, {sources:[source,source]}, {version:2,sources:[]}]) {
    assert.throws(() => parseSettings(value));
  }
  assert.deepEqual(parseSettings({sources:[source]}).sources,[source]);
  assert.equal(parseSettings({version:1,sources:[],portableRoot:"D:\\Apps"}).portableRoot,"D:\\Apps");
});

test("settings reject reserved source identities and catalogs above the supported bound",()=>{
 for(const id of ["constructor","toString","_hidden","a/b","a".repeat(129)])assert.throws(()=>parseSettings({sources:[{...source,id}]}));
 assert.throws(()=>parseSettings({sources:Array.from({length:1001},(_,i)=>({...source,id:"app-"+i}))}));
});

test("settings migration keeps one canonical favorite list and normalizes organization",()=>{
 const settings=parseSettings({sources:[{...source,favorite:true}],plugins:{pinned:["a","gone"],libraryOrganization:{categories:["Tools"],assignments:{a:["tools"],gone:["Tools"]}}}});
 assert.deepEqual(settings.plugins.favorites,["a"]);
 assert.deepEqual(settings.plugins.pinned,["a"]);
 assert.deepEqual(settings.plugins.libraryOrganization.assignments,{a:["Tools"]});
 assert.deepEqual(parseSettings({...settings,plugins:{...settings.plugins,favorites:[]}}).plugins.favorites,[]);
});
