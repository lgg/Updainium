import {test} from "node:test";import assert from "node:assert/strict";import {historyEntry,normalizeHistory,reconcileHistory} from "./operationHistory.ts";import type {TrackedSource} from "./catalog.ts";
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
