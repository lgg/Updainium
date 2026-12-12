import test from "node:test";
import assert from "node:assert/strict";
import {mergeReviewedCatalog} from "../src/lib/catalogScopeMerge.ts";
const key=row=>row.url.toLowerCase();
const publicRow={id:"a",url:"https://github.com/a/b",assetPattern:"local"};
test("private provenance and per-source credential scope are independently protected",()=>{
 const incoming=[{...publicRow,id:"b",privateCatalogOrigin:true},{...publicRow,id:"c",privateProvider:"github"},{...publicRow,id:"d"},{id:"e",url:"https://github.com/a/c",privateCatalogOrigin:true}];
 const result=mergeReviewedCatalog([publicRow],incoming,key);
 assert.equal(result.added,1);assert.equal(result.skipped,1);assert.equal(result.conflicts,2);
 assert.equal(result.sources[0],publicRow);assert.equal(result.sources[1].privateCatalogOrigin,true);
});
test("existing private entries cannot be silently reclassified as public",()=>{
 const local={...publicRow,privateProvider:"github",privateCatalogOrigin:true};
 const result=mergeReviewedCatalog([local],[publicRow,{...local,id:"b"}],key);
 assert.equal(result.conflicts,1);assert.equal(result.skipped,1);assert.equal(result.sources[0],local);
});
test("ambiguous legacy duplicates are not accepted as a matching scope",()=>{
 const result=mergeReviewedCatalog([publicRow,{...publicRow,id:"b"}],[{...publicRow,id:"c"}],key);
 assert.equal(result.conflicts,1);assert.equal(result.added,0);assert.equal(result.skipped,0);
 assert.throws(()=>mergeReviewedCatalog([publicRow],[{...publicRow,url:"https://github.com/a/c"}],key),/Duplicate local source ID/);
});
