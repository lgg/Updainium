import {test} from "node:test";
import assert from "node:assert/strict";
import {parseLocalInventory,importObservations,originOf,authorityOf,classifyEntries,forgetEntries,reviewedInventoryIds,type InventoryCandidate} from "./localInventory.ts";
const now=Date.now();
const a:InventoryCandidate={adapter:"steam",nativeId:"42",scope:"library",name:"Fixture",path:"/games/A",build:"123"};
const ids=["local-00000000-0000-4000-8000-000000000001","local-00000000-0000-4000-8000-000000000002"];
test("same exact observation refreshes without granting ownership, other path stays distinct",()=>{
 let index=0;let state=importObservations(parseLocalInventory(undefined),[a,{...a,path:"/games/B"}],now,()=>ids[index++]);
 assert.equal(state.entries.length,2);assert.equal(originOf(state.entries[0]),"steam");assert.equal(authorityOf(state.entries[0]),"unknown");
 state=classifyEntries(state,[ids[0]],"manual","vendor");
 state=importObservations(state,[{...a,build:"456"}],now+1,()=>{throw Error("must not allocate")});
 assert.equal(state.entries[0].build,"456");assert.equal(originOf(state.entries[0]),"manual");assert.equal(authorityOf(state.entries[0]),"vendor");
 state=classifyEntries(state,[ids[0]],undefined,undefined);
 assert.equal(originOf(state.entries[0]),"steam");assert.equal(authorityOf(state.entries[0]),"unknown");
 assert.equal(forgetEntries(state,[ids[0]]).entries.length,1);
});
test("duplicate or malformed observations and stale selections fail atomically",()=>{
 const empty=parseLocalInventory(undefined);
 assert.throws(()=>importObservations(empty,[a,a],now,()=>ids[0]));
 assert.throws(()=>importObservations(empty,[{...a,name:"bad\nname"}],now,()=>ids[0]));
 assert.throws(()=>classifyEntries(empty,[ids[0]],"steam","launcher"));
 const state=importObservations(empty,[a],now,()=>ids[0]);
 assert.deepEqual(parseLocalInventory(JSON.parse(JSON.stringify(state))),state);
 assert.throws(()=>parseLocalInventory({...state,entries:[state.entries[0],state.entries[0]]}));
 assert.throws(()=>parseLocalInventory({...state,entries:[{...state.entries[0],authorityOverride:"execute"}]}));
});
test("observations ignore unrecognized executable or network fields",()=>{
 const state=importObservations(parseLocalInventory(undefined),[{...a,url:"https://example.test/a/b",command:"run"} as InventoryCandidate],now,()=>ids[0]);
 assert.equal(Object.hasOwn(state.entries[0],"url"),false);assert.equal(Object.hasOwn(state.entries[0],"command"),false);
});

test("changing only one classification preserves the other and OS evidence is independent",()=>{const state=importObservations(parseLocalInventory(undefined),[{...a,adapter:"macos-system"}],now,()=>ids[0]);assert.equal(originOf(state.entries[0]),"os");let changed=classifyEntries(state,[ids[0]],"manual","vendor");changed=classifyEntries(changed,[ids[0]],"keep","os");assert.equal(originOf(changed.entries[0]),"manual");assert.equal(authorityOf(changed.entries[0]),"os");changed=classifyEntries(changed,[ids[0]],undefined,"keep");assert.equal(originOf(changed.entries[0]),"os");assert.equal(authorityOf(changed.entries[0]),"os");});


test("older previews cannot overwrite newer observations or refresh their timestamp",()=>{
 const initial=importObservations(parseLocalInventory(undefined),[a],now,()=>ids[0]);
 const newer=importObservations(initial,[{...a,build:"456"}],now+1,()=>ids[1]);
 assert.throws(()=>importObservations(newer,[a],now,()=>ids[1]),/older/);
 assert.equal(newer.entries[0].build,"456");
 assert.equal(newer.entries[0].observedAt,now+1);
 assert.throws(()=>importObservations(newer,[],now+1,()=>ids[1]));
});
test("classification and forget reviews reject changed evidence and classification atomically",()=>{
 const state=importObservations(parseLocalInventory(undefined),[a],now,()=>ids[0]);
 const review=[state.entries[0]];
 assert.deepEqual(reviewedInventoryIds(state,review),[ids[0]]);
 const newer=importObservations(state,[{...a,build:"456"}],now+1,()=>ids[1]);
 const assigned=classifyEntries(state,[ids[0]],"manual","vendor");
 for(const changed of [newer,assigned,forgetEntries(state,[ids[0]])])assert.throws(()=>reviewedInventoryIds(changed,review),/selection changed/);
 assert.throws(()=>reviewedInventoryIds(state,[...review,...review]));
 assert.throws(()=>reviewedInventoryIds(state,[]));
});

test("conflicting equal-clock observations cannot replace exact saved evidence",()=>{
 const state=importObservations(parseLocalInventory(undefined),[a],now,()=>ids[0]);
 assert.deepEqual(importObservations(state,[a],now,()=>ids[1]),state);
 assert.throws(()=>importObservations(state,[{...a,build:"different"}],now,()=>ids[1]),/same timestamp/);
 assert.throws(()=>importObservations(state,[{...a,evidence:"launcher-registration"}],now,()=>ids[1]),/same timestamp/);
 assert.throws(()=>importObservations({...state,entries:[state.entries[0],state.entries[0]]},[a],now+1,()=>ids[1]));
 for(const name of ["bad\u0085name","bad\ud800name"])assert.throws(()=>importObservations(state,[{...a,name}],now+1,()=>ids[1]));
});

test("direct classification and forgetting reject ambiguous durable state and duplicate selections",()=>{
 const state=importObservations(parseLocalInventory(undefined),[a],now,()=>ids[0]);
 for(const selection of [[],[ids[0],ids[0]],[ids[1]]]){
   assert.throws(()=>classifyEntries(state,selection,"manual","vendor"));
   assert.throws(()=>forgetEntries(state,selection));
 }
 const ambiguous={...state,entries:[state.entries[0],state.entries[0]]};
 assert.throws(()=>classifyEntries(ambiguous,[ids[0]],"manual","vendor"));
 assert.throws(()=>forgetEntries(ambiguous,[ids[0]]));
 assert.throws(()=>reviewedInventoryIds(ambiguous,state.entries));
});

test("clock rollback retains persisted observations for review instead of invalidating the inventory",()=>{
 const state=importObservations(parseLocalInventory(undefined),[a],now,()=>ids[0]);
 const future={...state,entries:[{...state.entries[0],observedAt:now+7*86400000}]};
 assert.deepEqual(parseLocalInventory(future),future);
 assert.throws(()=>importObservations(state,[a],now+7*86400000,()=>ids[1]));
 assert.throws(()=>importObservations(future,[a],now,()=>ids[1]),/older/);
 assert.throws(()=>parseLocalInventory({...state,entries:[{...state.entries[0],observedAt:8640000000000001}]}));
});
