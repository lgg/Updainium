import test from "node:test";
import assert from "node:assert/strict";
import {LibraryObservationCache} from "../src/lib/libraryObservationCache.ts";
test("library reentry only reuses current binding and original observation time",()=>{
 const cache=new LibraryObservationCache(2,30);
 cache.put("a","original",{version:"1"},100);
 assert.equal(cache.get("a","original",129).at,100);
 assert.equal(cache.get("a","original",130),undefined);
 cache.put("a","original",{version:"1"},150);
 assert.equal(cache.get("a","changed",151),undefined);
 cache.put("a","original",{version:"1"},160);
 cache.invalidate("a");assert.equal(cache.get("a","original",161),undefined);
});
test("observation cache is bounded and removes deleted entries",()=>{
 const cache=new LibraryObservationCache(2,100);
 for(const id of ["a","b","c"])cache.put(id,id,id,100);
 assert.equal(cache.get("a","a",101),undefined);
 cache.retain(new Set(["c"]));
 assert.equal(cache.get("b","b",101),undefined);
 assert.equal(cache.get("c","c",101).value,"c");
});
