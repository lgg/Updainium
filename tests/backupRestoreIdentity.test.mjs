import test from "node:test";
import assert from "node:assert/strict";
import {createBackup,restoreSources,restorePortablePreferences} from "../src/lib/backup.ts";
const s=(id,url)=>({id,repo:"app",url,version:"",assetName:"",assetUrl:"",checkedAt:"",error:""});
test("restore preferences attach to actual restored identities, not colliding IDs",()=>{
 const backup=createBackup({sources:[s("old","https://github.com/a/b")],backgroundEnabled:false,plugins:{favorites:["old"],sort:{sortBy:"author",sortDirection:"desc"},applicationView:"ignored"}},false);
 const restored=restoreSources(backup,[s("old","https://github.com/c/d"),s("new","https://github.com/A/B")],"merge");
 assert.equal(restored.length,2);
 const p=restorePortablePreferences(backup,restored);
 assert.deepEqual(p.favorites,["new"]);assert.deepEqual(p.sort,{sortBy:"author",sortDirection:"desc"});assert.equal(p.applicationView,"ignored");
});
