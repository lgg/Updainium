import { test } from "node:test";
import assert from "node:assert/strict";
import { createStartupViewCache, startupRowsForView, acceptStartupScan, type StartupView } from "../src/lib/startupView.ts";
import { startupContractVersion, canToggleStartup, type StartupEntry } from "../src/lib/startupContract.ts";

const row: StartupEntry = { adapter:"xdg",id:"app",name:"App",scope:"user",kind:"application",trigger:"login",configured:"enabled",runtime:"unknown",canToggle:true,revision:"a".repeat(64) };
const view: StartupView = {result:{contractVersion:startupContractVersion,cancelled:false,adapters:[{adapter:"xdg",entries:[row],complete:true}]},query:"App",section:"application",filters:{scope:"user"},page:2,scrollTop:120,includeDiagnostics:true};

test("startup route cache retains filters, page and observation without sharing mutable state",()=>{
 const cache=createStartupViewCache();
 assert.equal(cache.read(),null);
 cache.save(view);
 const restored=cache.read()!;
 assert.deepEqual(restored,view);
 restored.filters.scope="system";
 restored.result!.adapters[0].entries[0].name="Other";
 assert.deepEqual(cache.read(),view);
});

test("retained startup observations remain visible but cannot authorize actions",()=>{
 const fresh=startupRowsForView(view.result,view.section,view.query,view.filters,false);
 const cached=startupRowsForView(view.result,view.section,view.query,view.filters,true);
 assert.equal(fresh.length,1);
 assert.equal(canToggleStartup(fresh[0]),true);
 assert.equal(cached.length,1);
 assert.equal(cached[0].name,"App");
 assert.equal(canToggleStartup(cached[0]),false);
 assert.equal(cached[0].canReview,false);
 assert.deepEqual(cached[0].runtimeActions,[]);
});

test("fresh partial scans still cannot authorize mutations",()=>{
 const rows=startupRowsForView({...view.result!,cancelled:true},"all","",{},false);
 assert.equal(rows.length,1);
 assert.equal(canToggleStartup(rows[0]),false);
});

test("retained service rows cannot review eligibility or control runtime",()=>{
 const service: StartupEntry={...row,adapter:"systemd-user",kind:"service",runtime:"active",canReview:true,runtimeActions:["stop","restart"]};
 const result: StartupView["result"]={contractVersion:startupContractVersion,cancelled:false,adapters:[{adapter:"systemd-user",entries:[service],complete:true}]};
 const fresh=startupRowsForView(result,"service","",{},false)[0];
 const retained=startupRowsForView(result,"service","",{},true)[0];
 assert.equal(fresh.canReview,true);
 assert.deepEqual(fresh.runtimeActions,["stop","restart"]);
 assert.equal(retained.canReview,false);
 assert.equal(retained.canToggle,false);
 assert.deepEqual(retained.runtimeActions,[]);
});

test("cancelled refresh retains prior results without granting mutation authority",()=>{
 const previous=view.result!;
 const next=acceptStartupScan(previous,{contractVersion:startupContractVersion,cancelled:true,adapters:[]});
 assert.equal(next.result,previous);
 assert.equal(next.stale,true);
 assert.equal(next.cancelled,true);
 assert.equal(canToggleStartup(startupRowsForView(next.result,"all","",{},next.stale)[0]),false);
});
test("first cancelled scan remains partial and a subsequent complete scan replaces it",()=>{
 const partial={...view.result!,cancelled:true};
 const first=acceptStartupScan(null,partial);
 assert.equal(first.result,partial);
 assert.equal(first.stale,true);
 assert.equal(canToggleStartup(startupRowsForView(first.result,"all","",{},first.stale)[0]),false);
 const refreshed=acceptStartupScan(first.result,view.result!);
 assert.equal(refreshed.stale,false);
 assert.equal(refreshed.cancelled,false);
 assert.equal(canToggleStartup(startupRowsForView(refreshed.result,"all","",{},refreshed.stale)[0]),true);
});
test("malformed startup scan envelope is rejected before replacing prior data",()=>{
 assert.throws(()=>acceptStartupScan(view.result,{contractVersion:startupContractVersion,cancelled:false,adapters:[{adapter:"xdg",complete:true,entries:null as unknown as StartupEntry[]}]}));
});
