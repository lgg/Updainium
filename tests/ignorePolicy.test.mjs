import test from "node:test";
import assert from "node:assert/strict";
import {ignoreTimestamp,isIgnored,isIgnoreExpired} from "../src/lib/ignorePolicy.ts";
const now=new Date("2026-12-10T00:00:00Z");
test("ignore policy fails closed on malformed or locale-dependent timestamps",()=>{
 for(const value of ["","invalid","2026-12-09\n","12/09/2026","2026-02-30","2026-12-09T25:00:00Z","2026-12-09T00:00:00","2026-12-09T00:00:00+99:00","Wed, 09 Dec 2025 00:00:00 GMT",false]){
   assert.equal(ignoreTimestamp(value),undefined,value);
   assert.equal(isIgnored({ignoredUntil:value},now),true,value);
   assert.equal(isIgnoreExpired({ignoredUntil:value},now),false,value);
 }
 assert.equal(isIgnored({ignoreIndefinitely:"false"},now),true);
 assert.equal(isIgnored({ignoreIndefinitely:false},now),false);
 assert.equal(isIgnored({ignoreIndefinitely:true},now),true);
});
test("date-only, RFC3339 and HTTP-date deadlines retain the same UTC instant",()=>{
 const past=Date.parse("2026-12-09T00:00:00Z");
 for(const value of ["2026-12-09","2026-12-09T00:00:00Z","2026-12-09T03:00:00+03:00","Wed, 09 Dec 2026 00:00:00 GMT","Wednesday, 09-Dec-26 00:00:00 GMT","Wed Dec  9 00:00:00 2026"]){
   assert.equal(ignoreTimestamp(value),past,value);
   assert.equal(isIgnored({ignoredUntil:value},now),false,value);
   assert.equal(isIgnoreExpired({ignoredUntil:value},now),true,value);
 }
 assert.equal(isIgnored({ignoredUntil:"2026-12-11"},now),true);
 assert.equal(isIgnoreExpired({ignoredUntil:"2026-12-10"},now),true);
 assert.equal(isIgnored({ignoredUntil:"2026-12-10"},now),false);
});
