import test from "node:test";
import assert from "node:assert/strict";
import {transferPercent,transferFor} from "../src/lib/transferPresentation.ts";
const p={downloadId:"app",phase:"downloading",received:999,total:1000};
test("percent describes bytes, never closing, verification or installation",()=>{
 assert.equal(transferPercent(p),99);
 assert.equal(transferPercent({...p,received:1000}),100);
 assert.equal(transferPercent({...p,phase:"paused"}),99);
 for(const phase of ["closing","verifying","opening","installing"])assert.equal(transferPercent({...p,phase}),null);
 for(const total of [null,0,998,NaN])assert.equal(transferPercent({...p,total}),null);
 assert.equal(transferPercent({...p,received:-1}),null);
});
test("progress from a previous batch item is not displayed on the next",()=>{
 assert.equal(transferFor("other",p),null);assert.equal(transferFor(null,p),null);assert.equal(transferFor("app",p),p);
});
