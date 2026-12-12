import test from "node:test";
import assert from "node:assert/strict";
import {applyVerifiedNativeCompletion} from "../src/lib/nativeCompletionHistory.ts";
const record={attemptId:"a",sourceId:"s",identity:{manager:"flatpak",source:"flathub",id:"org.Example",scope:"user",variant:"x86_64/stable"},kind:"update",from:"1",to:"1",fromRevision:"a".repeat(64),toRevision:"b".repeat(64),verifiedCompletion:{installedVersion:"1",at:100}};
const history={id:"a",sourceId:"s",sourceRef:"flatpak / flathub / org.Example / user / x86_64/stable",operation:"update",outcome:"reconciliation-required",at:50,from:"1",to:"1",fromRevision:record.fromRevision,toRevision:record.toRevision,errorCode:"unknown"};
test("lost response can commit same-display-version exact native revision history",()=>{
 const rows=applyVerifiedNativeCompletion([history],record);
 assert.equal(rows[0].outcome,"completed");assert.equal(rows[0].at,50);assert.equal(rows[0].toRevision,record.toRevision);assert.equal(rows[0].errorCode,undefined);
 assert.deepEqual(applyVerifiedNativeCompletion(rows,record),rows);
 assert.equal(history.outcome,"reconciliation-required");
});
test("completion refuses wrong identity, target, revision, duplicate attempt or missing receipt",()=>{
 for(const bad of [{...record,sourceId:"other"},{...record,to:"2"},{...record,toRevision:"c".repeat(64)},{...record,verifiedCompletion:null},{...record,verifiedCompletion:{installedVersion:null,at:100}}]){
  assert.throws(()=>applyVerifiedNativeCompletion([history],bad));
 }
 assert.throws(()=>applyVerifiedNativeCompletion([history,history],record));
 assert.throws(()=>applyVerifiedNativeCompletion([{...history,outcome:"failed"}],record));
});
test("unversioned install records verified actual version; uninstall records no target",()=>{
 const base={...record,from:null,to:null,fromRevision:null,toRevision:null,identity:{manager:"apt",source:"apt",id:"a:amd64",scope:"system"}};
 const row={...history,sourceRef:"apt / apt / a:amd64 / system",from:undefined,to:undefined,fromRevision:undefined,toRevision:undefined,operation:"install"};
 const install=applyVerifiedNativeCompletion([row],{...base,kind:"install",verifiedCompletion:{installedVersion:"2",at:100}});
 assert.equal(install[0].to,"2");
 const uninstall=applyVerifiedNativeCompletion([{...row,operation:"uninstall",from:"2"}],{...base,kind:"uninstall",from:"2",verifiedCompletion:{installedVersion:null,at:100}});
 assert.equal(uninstall[0].to,undefined);assert.equal(uninstall[0].outcome,"completed");
});
