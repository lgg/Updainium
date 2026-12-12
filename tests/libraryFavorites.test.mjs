import test from "node:test";
import assert from "node:assert/strict";
import {isFavoriteSource,applyFavoriteIdsToSources,filterApplications,getApplicationCounts,unmarkFavorite} from "../src/lib/applicationFilters.ts";
test("an explicit canonical favorites list supersedes all legacy flags",()=>{
 const a={id:"app",favorited:true,isFavourite:true};
 const b={id:"other"};
 assert.equal(isFavoriteSource(a),true);
 assert.equal(isFavoriteSource(a,[]),false);
 assert.equal(isFavoriteSource(a,new Set()),false);
 assert.equal(isFavoriteSource(b,["other"]),true);
 assert.deepEqual(filterApplications([a,b],{filters:["favorites"],favorites:[]}),[]);
 assert.equal(getApplicationCounts([a,b],{favorites:["other"]}).favorites,1);
 assert.equal(isFavoriteSource(unmarkFavorite(a)),false);
 const restored=applyFavoriteIdsToSources([a,b],["other"]);
 assert.equal(isFavoriteSource(restored[0]),false);
 assert.equal(isFavoriteSource(restored[1]),true);
});
