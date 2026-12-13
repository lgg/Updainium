import {test} from "node:test";import assert from "node:assert/strict";import {historyEntry,normalizeHistory,reconcileHistory,pendingInstaller,directInstallationBinding,appendHistory} from "./operationHistory.ts";import type {TrackedSource} from "./catalog.ts";
test("operation history stores categorical errors and verifies only changed exact target",()=>{const source={id:"app",repo:"github.com/owner/app"} as TrackedSource;const opened=historyEntry(source,"update","installer-opened","1.0","2.0");assert.equal(reconcileHistory([opened],"app","1.0",opened.sourceRef).length,1);const verified=reconcileHistory([opened],"app","2.0",opened.sourceRef);assert.equal(verified.at(-1)?.outcome,"verified");assert.equal(reconcileHistory(verified,"app","2.0",opened.sourceRef).length,2);const error=historyEntry(source,"install","failed",undefined,"2.0","https://example.com?token=secret network failure");assert.equal(error.errorCode,"network");assert.ok(!JSON.stringify(error).includes("secret"));assert.equal(normalizeHistory(Array(300).fill(error)).length,200);});

test("a later uninstall or rollback prevents stale installer reconciliation",()=>{const source={id:"app",repo:"github.com/owner/app"} as TrackedSource;const opened=historyEntry(source,"update","installer-opened","1.0","2.0");for(const operation of ["uninstall","rollback"] as const){const later=historyEntry(source,operation,"completed","2.0","1.0");const entries=[opened,later];assert.equal(reconcileHistory(entries,"app","2.0",opened.sourceRef),entries);}});

test("history preserves the source at execution and never reconciles it through a different source",()=>{
  const source={id:"app",repo:"github.com/owner/app"} as TrackedSource;
  const entry=historyEntry(source,"update","installer-opened","1.0","2.0");
  assert.equal(entry.sourceRef,"github.com/owner/app");
  assert.equal(normalizeHistory([entry])[0].sourceRef,entry.sourceRef);
  assert.equal(reconcileHistory([entry],"app","2.0","winget / winget / Owner.App / user").length,1);
  assert.equal(reconcileHistory([entry],"app","2.0",entry.sourceRef).length,2);
  assert.equal(normalizeHistory([{...entry,sourceRef:"https://example.com?token=secret"}])[0].sourceRef,undefined);
});

test("reconciliation requires the original source and distinguishes private providers and ports",()=>{const source={id:"app",repo:"git.example/team/app",url:"https://git.example:8443/team/app",privateProvider:"gitlab"} as TrackedSource;const entry=historyEntry(source,"update","installer-opened","1","2");assert.equal(entry.sourceRef,"gitlab / git.example:8443/team/app");assert.equal(reconcileHistory([entry],"app","2",undefined).length,1);assert.equal(reconcileHistory([{...entry,sourceRef:undefined}],"app","2",entry.sourceRef).length,1);assert.equal(reconcileHistory([entry],"app","2",entry.sourceRef).at(-1)?.outcome,"verified");});


test("legacy unbound history cannot verify a new observation without a source",()=>{
  const source={id:"app"} as TrackedSource;
  const entry=historyEntry(source,"update","installer-opened","1","2");
  assert.equal(entry.sourceRef,undefined);
  const history=[entry];
  assert.equal(reconcileHistory(history,"app","2",undefined),history);
});


test("native and managed reconciliation uses exact versions, including build identifiers",()=>{
 const source={id:"app",repo:"a/b"} as TrackedSource;
 const entry=historyEntry(source,"update","installer-opened","1.0+build1","1.0+build2");
 const entries=[entry];
 assert.equal(reconcileHistory(entries,"app","1.0+build3",entry.sourceRef,true),entries);
 assert.equal(reconcileHistory(entries,"app","1.0+build1",entry.sourceRef,true),entries);
 assert.equal(reconcileHistory(entries,"app","1.0+build2",entry.sourceRef,true).at(-1)?.outcome,"verified");
 const ordinary=historyEntry(source,"update","installer-opened","1.0","2.0");
 assert.equal(reconcileHistory([ordinary],"app","v2.0.0",ordinary.sourceRef).at(-1)?.outcome,"verified");
 const ambiguous=[entry,{...entry}];
 assert.equal(reconcileHistory(ambiguous,"app","1.0+build2",entry.sourceRef,true),ambiguous);
});
test("history retains supported long identities and rejects invalid timestamps",()=>{
 const source={id:"app",repo:"a/b"} as TrackedSource;
 const from="release-"+"a".repeat(300),to="release-"+"b".repeat(300);
 const entry=historyEntry(source,"update","installer-opened",from,to);
 assert.equal(normalizeHistory([entry])[0].to,to);
 assert.equal(normalizeHistory([entry])[0].from,from);
 assert.equal(normalizeHistory([{...entry,at:8640000000000001},{...entry,at:1.5}]).length,0);
});

test("direct installer verification requires the originally reviewed native identifier",()=>{
 const source={id:"app",repo:"github.com/owner/app",appIdentifier:"Vendor.Product"} as TrackedSource;
 const entry=historyEntry(source,"update","installer-opened","1","2");
 const history=normalizeHistory([entry]);
 assert.equal(history[0].installationBinding,"Vendor.Product");
 assert.equal(reconcileHistory(history,"app","2",entry.sourceRef,false,"Other.Product"),history);
 assert.equal(reconcileHistory(history,"app","2",entry.sourceRef,false,null),history);
 assert.equal(reconcileHistory(history,"app","2",entry.sourceRef,false,directInstallationBinding(source)).at(-1)?.outcome,"verified");
 const legacy=normalizeHistory([{...entry,installationBinding:undefined}]);
 assert.equal(reconcileHistory(legacy,"app","2",entry.sourceRef,false,"Vendor.Product"),legacy);
 assert.equal(pendingInstaller(legacy,source)?.outcome,"installer-opened");
 assert.equal(pendingInstaller(history,{...source,repo:"another/repo"}),undefined);
 assert.equal(pendingInstaller([...history,{...entry,id:"next",outcome:"verified"}],source),undefined);
});

test("unrelated predownloads cannot evict unresolved direct installer or native intent",()=>{
 const source={id:"app",repo:"a/b",appIdentifier:"Vendor.App"} as TrackedSource;
 const pending=historyEntry(source,"update","installer-opened","1","2");
 const native=historyEntry({...source,id:"native"},"update","reconciliation-required","1","2");
 let entries=[pending,native];
 for(let i=0;i<250;i++)entries=appendHistory(entries,historyEntry({...source,id:"other"},"predownload","downloaded"));
 const restored=normalizeHistory(JSON.parse(JSON.stringify(entries)));
 assert.equal(restored.length,200);
 assert.equal(pendingInstaller(restored,source)?.id,pending.id);
 assert.ok(restored.some(entry=>entry.id===native.id));
 assert.equal(reconcileHistory(restored,source.id,"2",pending.sourceRef,false,"Vendor.App").at(-1)?.outcome,"verified");
});
test("history capacity refuses a new operation instead of discarding protected intent",()=>{
 const source={id:"app",repo:"a/b"} as TrackedSource;
 const entries=Array.from({length:200},(_,i)=>historyEntry({...source,id:"app-"+i},"install","reconciliation-required",undefined,"1"));
 assert.throws(()=>appendHistory(entries,historyEntry(source,"install","reconciliation-required",undefined,"1")));
 assert.throws(()=>appendHistory(entries,historyEntry(source,"predownload","downloaded")));
 assert.equal(entries.length,200);
});
