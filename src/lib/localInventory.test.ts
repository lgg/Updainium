import {test} from "node:test";
import assert from "node:assert/strict";
import {parseLocalInventory,importObservations,originOf,authorityOf,classifyEntries,forgetEntries,type InventoryCandidate} from "./localInventory.ts";
const now=Date.now();
const a:InventoryCandidate={adapter:"steam",nativeId:"42",scope:"library",name:"Fixture",path:"/games/A",build:"123"};
const ids=["local-00000000-0000-4000-8000-000000000001","local-00000000-0000-4000-8000-000000000002"];
test("same exact observation refreshes without granting ownership, other path stays distinct",()=>{
 let index=0;let state=importObservations(parseLocalInventory(undefined),[a,{...a,path:"/games/B"}],now,()=>ids[index++]);
 assert.equal(state.entries.length,2);assert.equal(originOf(state.entries[0]),"steam");assert.equal(authorityOf(state.entries[0]),"unknown");
 state=classifyEntries(state,[ids[0]],"manual","vendor");
 state=importObservations(state,[{...a,build:"456"}],now,()=>{throw Error("must not allocate")});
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
