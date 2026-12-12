import {test} from "node:test";
import assert from "node:assert/strict";
import {startupRows,startupAdapterComplete,startupCapability,canToggleStartup,startupFilterOptions,startupSourceFilter,startupSourceUrl,replaceStartupEntry,type StartupInventory,type StartupEntry} from "../src/lib/startupContract.ts";
const base:StartupEntry={id:"app",adapter:"xdg",name:"App",scope:"user",kind:"application",trigger:"login",configured:"enabled",runtime:"unknown",canToggle:true,revision:"a".repeat(64)};
test("startup rows keep scope and source and gate partial inventories",()=>{const inv:StartupInventory={contractVersion:1,cancelled:false,adapters:[{adapter:"xdg",entries:[base],complete:true},{adapter:"other",entries:[{...base,adapter:"other",scope:"system",kind:"service"}],complete:false}]};assert.equal(startupRows(inv,"all","").length,2);assert.equal(startupRows(inv,"service","system")[0].canToggle,false);assert.equal(canToggleStartup(startupRows(inv,"application","user")[0]),true);assert.equal(canToggleStartup(startupRows({...inv,cancelled:true},"application","")[0]),false);assert.equal(startupRows({...inv,contractVersion:2},"all","").length,0);});

test("startup search includes confirmed catalog ownership without guessing by display name",()=>{const inv:StartupInventory={contractVersion:1,cancelled:false,adapters:[{adapter:"xdg",complete:true,entries:[{...base,id:"first",trackedSourceId:"local-123",trackedSourceName:"owner/repository"},{...base,id:"second"}]}]};assert.deepEqual(startupRows(inv,"application","owner/repository").map(row=>row.id),["first"]);assert.deepEqual(startupRows(inv,"application","local-123").map(row=>row.id),["first"]);assert.equal(startupRows(inv,"application","App").length,2);});

test("exact startup facets combine independently without name-based ownership",()=>{
 const other={...base,id:"other",adapter:"systemd-user",scope:"system",kind:"service",trigger:"boot",configured:"disabled",runtime:"inactive",trackedSourceId:"tracked"};
 const inv:StartupInventory={contractVersion:1,cancelled:false,adapters:[{adapter:"xdg",complete:true,entries:[base]},{adapter:"systemd-user",complete:true,entries:[other]}]};
 const rows=startupRows(inv,"all","");
 assert.deepEqual(startupFilterOptions(rows,"scope"),["system","user"]);
 assert.deepEqual(startupRows(inv,"all","App",{scope:"system",configured:"disabled",ownership:"tracked"}).map(row=>row.id),["other"]);
 assert.deepEqual(startupRows(inv,"all","",{adapter:"xdg",ownership:"unmatched"}).map(row=>row.id),["app"]);
 assert.deepEqual(startupRows(inv,"service","",{trigger:"login"}),[]);
});
test("duplicate or mismatched native responses cannot acquire review capabilities",()=>{
 const inv:StartupInventory={contractVersion:1,cancelled:false,adapters:[{adapter:"xdg",complete:true,entries:[base,{...base},{...base,id:"mismatch",adapter:"other"}]}]};
 assert.deepEqual(startupRows(inv,"all",""),[]);
 const duplicateAdapters={...inv,adapters:[{adapter:"xdg",complete:true,entries:[base]},{adapter:"xdg",complete:true,entries:[{...base,id:"other"}]}]};
 assert.equal(startupRows(duplicateAdapters,"all","").every(row=>!canToggleStartup(row)),true);
});
test("startup response preserves reviewed identity except explicit XDG override transitions",()=>{
 const inv:StartupInventory={contractVersion:1,cancelled:false,adapters:[{adapter:"xdg",complete:true,entries:[base]}]};
 const updated={...base,configured:"disabled",revision:"b".repeat(64)};
 assert.equal(replaceStartupEntry(inv,base,updated).adapters[0].entries[0].configured,"disabled");
 for(const bad of [{...updated,id:"other"},{...updated,scope:"system"},{...updated,adapter:"other"}])assert.throws(()=>replaceStartupEntry(inv,base,bad));
 assert.throws(()=>replaceStartupEntry(inv,{...base,revision:"c".repeat(64)},updated));
 assert.throws(()=>replaceStartupEntry({...inv,cancelled:true},base,updated));
 const system={...base,scope:"system"};
 const systemInv={...inv,adapters:[{...inv.adapters[0],entries:[system]}]};
 assert.throws(()=>replaceStartupEntry(systemInv,system,updated));
 const disabled=replaceStartupEntry(systemInv,system,updated,true);
 assert.equal(disabled.adapters[0].entries[0].scope,"user");
 assert.equal(replaceStartupEntry(disabled,updated,system,true).adapters[0].entries[0].scope,"system");
});

test("a malformed row disables review for the whole adapter and stale trigger cannot mutate",()=>{
 const good={...base,id:"good"};
 const inv:StartupInventory={contractVersion:1,cancelled:false,adapters:[{adapter:"xdg",complete:true,entries:[good,{...base},{...base}]}]};
 assert.equal(canToggleStartup(startupRows(inv,"all","")[0]),false);
 assert.throws(()=>replaceStartupEntry(inv,good,{...good,configured:"disabled"}));
 const current={...inv,adapters:[{...inv.adapters[0],entries:[good]}]};
 assert.throws(()=>replaceStartupEntry(current,{...good,trigger:"boot"},{...good,configured:"disabled"}));
});

test("tracked-app startup focus uses exact stable ID, not text matches",()=>{
 const inv:StartupInventory={contractVersion:1,cancelled:false,adapters:[{adapter:"xdg",complete:true,entries:[{...base,id:"first",trackedSourceId:"app-1"},{...base,id:"second",trackedSourceId:"app-10"},{...base,id:"app-1",name:"app-1"}]}]};
 assert.deepEqual(startupRows(inv,"all","",{sourceId:"app-1"}).map(row=>row.id),["first"]);
 assert.equal(startupSourceUrl("app-1"),"/startup?source=app-1");
 for(const bad of ["../app","a/b","x?x=1",".hidden","constructor","",null])assert.equal(startupSourceFilter(bad),"");
 assert.throws(()=>startupSourceUrl("../app"));
});

test("ambiguous rows are excluded even when their claimed adapter differs",()=>{
 const inv:StartupInventory={contractVersion:1,cancelled:false,adapters:[{adapter:"xdg",complete:true,entries:[base,{...base,adapter:"other"},{...base,id:"good"}]}]};
 assert.deepEqual(startupRows(inv,"all","").map(row=>row.id),["good"]);
 assert.equal(startupAdapterComplete(inv,inv.adapters[0]),false);
 assert.equal(canToggleStartup(startupRows(inv,"all","")[0]),false);
 const valid={...inv,adapters:[{...inv.adapters[0],entries:[base]}]};
 assert.throws(()=>replaceStartupEntry(valid,base,{...base,trigger:"boot",configured:"disabled"},true));
});

test("compiled adapter capability table prevents invented writable sources",()=>{
 assert.equal(startupCapability("constructor"),undefined);
 assert.equal(startupCapability("windows-services")?.toggle,false);
 assert.equal(startupCapability("systemd-user")?.runtime,true);
 for(const adapter of ["windows-services","invented-adapter","windows-registry"]){
   const row={...base,adapter,canReview:true};
   const inv:StartupInventory={contractVersion:1,cancelled:false,adapters:[{adapter,complete:true,entries:[row]}]};
   const [display]=startupRows(inv,"all","");
   assert.equal(canToggleStartup(display),false);
   assert.equal(display.canReview,false);
 }
});

test("case-equivalent Windows task rows never authorize a review or mutation",()=>{
 const task={...base,adapter:"windows-tasks",id:"\\Folder\\Task",canReview:true};
 const unrelated={...task,id:"\\Other"};
 const inventory:StartupInventory={contractVersion:1,cancelled:false,adapters:[{adapter:"windows-tasks",complete:true,entries:[task,{...task,id:task.id.toLowerCase()},unrelated]}]};
 assert.equal(startupAdapterComplete(inventory,inventory.adapters[0]),false);
 assert.deepEqual(startupRows(inventory,"all","").map(row=>[row.id,row.canToggle,row.canReview]),[[unrelated.id,false,false]]);
 assert.throws(()=>replaceStartupEntry(inventory,task,{...task,configured:"disabled"},true));
 const unix={...inventory,adapters:[{adapter:"xdg",complete:true,entries:[{...base,id:"App.desktop"},{...base,id:"app.desktop"}]}]};
 assert.equal(startupRows(unix,"all","").length,2);
});
