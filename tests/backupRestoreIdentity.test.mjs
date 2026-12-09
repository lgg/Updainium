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

import {combineRestoredPreferences,safeBackupCss,validThemeName} from "../src/lib/backupPreferences.ts";
test("replacement never reuses an unrelated historical app ID",()=>{
 const backup=createBackup({sources:[s("old","https://github.com/a/b")],backgroundEnabled:false},false);
 const restored=restoreSources(backup,[s("old","https://github.com/c/d")],"replace");
 assert.notEqual(restored[0].id,"old");
});
test("merge retains organization and local preferences for unrelated applications",()=>{
 const current={favorites:["keep","match"],libraryOrganization:{categories:["Tools"],assignments:{keep:["Tools"]},tags:{keep:["local"]}},updateChecks:{apps:{keep:{interval:"daily"},match:{interval:"daily"}}},localOnly:{ok:true}};
 const incoming={favorites:["new"],libraryOrganization:{categories:["tools"],assignments:{new:["tools"]},tags:{new:["imported"]}},updateChecks:{interval:"disabled",apps:{new:{interval:"disabled"}}}};
 const merged=combineRestoredPreferences(current,incoming,["keep","match","new"],new Set(["match","new"]),"merge");
 assert.deepEqual(merged.favorites,["keep","new"]);
 assert.deepEqual(merged.libraryOrganization.assignments,{keep:["Tools"],new:["Tools"]});
 assert.deepEqual(merged.libraryOrganization.tags,{keep:["local"],new:["imported"]});
 assert.deepEqual(merged.updateChecks.apps,{keep:{interval:"daily"},new:{interval:"disabled"}});
 assert.deepEqual(merged.localOnly,{ok:true});
});
test("portable CSS rejects image fetch functions and reserved filenames",()=>{
 assert.equal(safeBackupCss('body{background:image("//example.org/a")}'),false);
 assert.equal(safeBackupCss('body{color:red}'),true);
 for(const name of ["CON.css","LPT1.css","test .css"])assert.equal(validThemeName(name),false);
});
