import {test} from "node:test";
import assert from "node:assert/strict";
import {observeNativePackage,type NativeObservationDependencies} from "../src/lib/nativeObservation.ts";
import {nativeVersionValid,type PackageIdentity,type NativeQueryResult} from "../src/lib/packageIdentity.ts";
const identity:PackageIdentity={manager:"winget",id:"Vendor.App",source:"winget",scope:"user"};
const complete:NativeQueryResult={manager:"winget",packages:[{id:identity.id,source:identity.source,scope:identity.scope,version:"2"}],truncated:false};
const partial:NativeQueryResult={...complete,packages:[],truncated:true};
const deps=(overrides:Partial<NativeObservationDependencies>={}):NativeObservationDependencies=>({query:async()=>complete,exact:async()=>{throw Error("Unexpected exact query");},active:()=>true,enabled:()=>true,...overrides});
test("complete observations require no redundant exact query",async()=>{
  assert.deepEqual(await observeNativePackage(identity,"installed",deps()),{version:"2",complete:true});
});
test("partial WinGet inventory falls back to one exact query",async()=>{
  let calls=0;
  assert.deepEqual(await observeNativePackage(identity,"updates",deps({query:async()=>partial,exact:async(id,updates)=>{calls++;assert.deepEqual(id,identity);assert.equal(updates,true);return complete;}})),{version:"2",complete:true});
  assert.equal(calls,1);
});
test("disabled or stale observations never produce a version",async()=>{
  let active=true;
  assert.equal(await observeNativePackage(identity,"installed",deps({enabled:()=>false,query:async()=>{throw Error("Unexpected query");}})),undefined);
  assert.equal(await observeNativePackage(identity,"installed",deps({query:async()=>{active=false;return partial;},active:()=>active})),undefined);
  active=true;
  assert.equal(await observeNativePackage(identity,"installed",deps({query:async()=>partial,exact:async()=>{active=false;throw Error("cancelled");},active:()=>active})),undefined);
});
test("partial non-exact inventory is informative but cannot authorize a mutation",async()=>{
  const apt:PackageIdentity={manager:"apt",id:"curl:amd64",scope:"system",source:"apt"};
  const result={manager:"apt",packages:[{id:apt.id,source:apt.source,scope:apt.scope,version:"1"}],truncated:true};
  assert.deepEqual(await observeNativePackage(apt,"installed",deps({query:async()=>result})),{version:"1",complete:false});
});


test("malformed native versions cannot become fresh mutation evidence",async()=>{
 const invalid={...complete,packages:[{...complete.packages[0],version:"2\n3"}]};
 let calls=0;
 assert.deepEqual(await observeNativePackage(identity,"installed",deps({query:async()=>invalid,exact:async()=>{calls++;return complete;}})),{version:"2",complete:true});
 assert.equal(calls,1);
 assert.deepEqual(await observeNativePackage(identity,"installed",deps({query:async()=>invalid,exact:async()=>invalid})),{version:undefined,complete:false});
 const apt:PackageIdentity={manager:"apt",id:"curl:amd64",scope:"system",source:"apt"};
 const malformed:NativeQueryResult={manager:"apt",packages:[{id:apt.id,source:apt.source,scope:apt.scope,version:"invalid\nversion"}],truncated:false};
 assert.deepEqual(await observeNativePackage(apt,"updates",deps({query:async()=>malformed})),{version:undefined,complete:false});
});


test("an exact absence cannot contradict a matching installed row with an unknown version",async()=>{
 const unknown={...complete,packages:[{...complete.packages[0],version:undefined}]};
 const missing={...complete,packages:[]};
 assert.deepEqual(await observeNativePackage(identity,"installed",deps({query:async()=>unknown,exact:async()=>missing})),{version:undefined,complete:false});
 assert.deepEqual(await observeNativePackage(identity,"installed",deps({query:async()=>partial,exact:async()=>missing})),{version:null,complete:true});
});
test("valid native display versions are retained even if not valid command arguments",async()=>{
 const result={...complete,packages:[{...complete.packages[0],version:"1.2.3,456"}]};
 assert.deepEqual(await observeNativePackage(identity,"installed",deps({query:async()=>result})),{version:"1.2.3,456",complete:true});
});


test("native command versions reject trailing line breaks and punctuation prefixes",()=>{
 for(const value of ["","-2",".2","+2","2\n","2\n3","1.2,345"])assert.equal(nativeVersionValid(value),false);
 assert.equal(nativeVersionValid("2:1.0-1"),true);
});

test("RPM observations reject unknown installed origin and filter exact candidate repository",async()=>{
 const rpm={manager:"dnf",id:"curl.x86_64",source:"rpm",scope:"system"} as const;
 const result={manager:"dnf",packages:[{...rpm,version:"0:1-1",repository:"updates"},{...rpm,version:"0:2-1",repository:"other"}],truncated:false};
 const deps={query:async()=>result,exact:async()=>result,active:()=>true,enabled:()=>true,rpmRepository:"updates"};
 assert.deepEqual(await observeNativePackage(rpm,"updates",deps),{version:"0:1-1",complete:true});
 await assert.rejects(observeNativePackage(rpm,"installed",deps));
 assert.deepEqual(await observeNativePackage(rpm,"updates",{...deps,rpmRepository:"unknown"}),{version:undefined,complete:false});
});

test("revision-aware managers retain exact evidence and never certify missing revisions",async()=>{
  for(const [identity,revision] of [
    [{manager:"flatpak",id:"org.example.App",scope:"user",source:"flathub",variant:"x86_64/stable"},"a".repeat(64)],
    [{manager:"snap",id:"hello-world",scope:"system",source:"snap"},"42"]
  ] as const){
    const row={...identity,version:"2",revision};
    const query=(packages:NativeQueryResult["packages"]):NativeObservationDependencies=>deps({query:async()=>({manager:identity.manager,packages,truncated:false})});
    assert.deepEqual(await observeNativePackage(identity,"installed",query([row])),{version:"2",revision,complete:true});
    assert.deepEqual(await observeNativePackage(identity,"updates",query([{...row,revision:undefined}])),{version:"2",complete:false});
    assert.deepEqual(await observeNativePackage(identity,"updates",query([{...row,revision:"bad"}])),{version:"2",complete:false});
    assert.deepEqual(await observeNativePackage(identity,"updates",query([])),{version:null,complete:true});
    await assert.rejects(observeNativePackage(identity,"updates",query([row,{...row,revision:"bad"}])));
  }
});
