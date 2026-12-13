import test from "node:test";
import assert from "node:assert/strict";
import {formatReleaseDate} from "../src/lib/releaseDate.ts";
test("missing or malformed release dates never render an invented date",()=>{
 for(const value of [undefined,null,""," ","not a date",42,{}])assert.equal(formatReleaseDate(value,"Date unavailable"),"Date unavailable");
});
test("release history and detail share the same local calendar-day formatting",()=>{
 for(const value of ["2026-12-13T23:59:59Z","2026-12-14T00:00:00+02:00"]){
  assert.equal(formatReleaseDate(value,"unavailable"),new Intl.DateTimeFormat("en",{dateStyle:"medium"}).format(new Date(value)));
 }
});
