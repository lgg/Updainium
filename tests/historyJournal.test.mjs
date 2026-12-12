import test from "node:test";
import assert from "node:assert/strict";
import {finishHistoryAttempt} from "../src/lib/historyJournal.ts";
const pending={id:"attempt",sourceId:"app",sourceRef:"github.com/a/b",operation:"update",outcome:"reconciliation-required",at:100,from:"1",to:"2"};
const final={...pending,id:"new",outcome:"completed",at:200};
test("an exact durable attempt is finalized without duplicating history",()=>{
 const other={...pending,id:"other",sourceId:"other"};const before=[pending,other];
 const result=finishHistoryAttempt(before,"attempt",final);
 assert.deepEqual(result,[{...final,id:"attempt",at:100},other]);
 assert.equal(before[0].outcome,"reconciliation-required");
});
test("lost, ambiguous or rebound attempt cannot be reported as completed",()=>{
 for(const entries of [[],[pending,pending],[{...pending,outcome:"completed"}]])assert.throws(()=>finishHistoryAttempt(entries,"attempt",final));
 for(const changed of [{...final,sourceId:"other"},{...final,sourceRef:"github.com/a/c"},{...final,operation:"uninstall"},{...final,from:"3"},{...final,to:"3"}])assert.throws(()=>finishHistoryAttempt([pending],"attempt",changed));
});

test("a malformed outcome cannot finalize a pending attempt",()=>{
 const pending={id:"attempt",sourceId:"app",operation:"update",outcome:"reconciliation-required",at:1,from:"1",to:"2"};
 assert.throws(()=>finishHistoryAttempt([pending],"attempt",{...pending,outcome:"success"}));
});

test("installer finalization cannot replace the original native binding",()=>{
 const bound={...pending,installationBinding:"Vendor.App"};
 assert.throws(()=>finishHistoryAttempt([bound],"attempt",{...final,installationBinding:"Other.App"}));
 assert.throws(()=>finishHistoryAttempt([bound],"attempt",final));
 assert.throws(()=>finishHistoryAttempt([pending],"attempt",{...final,installationBinding:"Vendor.App"}));
 assert.equal(finishHistoryAttempt([bound],"attempt",{...final,installationBinding:"Vendor.App"})[0].installationBinding,"Vendor.App");
});
