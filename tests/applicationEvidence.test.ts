import test from "node:test";
import assert from "node:assert/strict";
import {isRecentSource,isIntelOnlySource,isDiscontinuedSource,getApplicationCounts,filterApplications} from "../src/lib/applicationFilters.ts";
import type {TrackedSource} from "../src/lib/catalog.ts";
const now=new Date("2026-12-13T12:00:00Z");
const source=(fields:Partial<TrackedSource>={}):TrackedSource=>({id:"a",repo:"a/b",url:"https://github.com/a/b",assetName:"app-x64.zip",assetUrl:"",version:"1",checkedAt:now.toISOString(),error:"",...fields});
test("Recent requires real bounded addition or release evidence, never refresh time or permanent flags",()=>{
 for(const row of [source(),source({error:"check failed",releaseDate:"2020-01-01"}),source({recent:true}),source({releaseDate:"2026-11-31"}),source({releaseDate:"2026-12-14"})])assert.equal(isRecentSource(row,{now}),false);
 for(const row of [source({addedAt:"2026-12-01"}),source({releaseDate:"2026-12-12T10:00:00Z"})])assert.equal(isRecentSource(row,{now}),true);
 assert.equal(isRecentSource(source({addedAt:"2026-01-01"}),{now}),false);
});
test("Intel exclusivity is not an asset preference, compatible architecture or name",()=>{
 for(const row of [source(),source({assetArchitecture:"x86_64"}),source({intelCompatible:true}),source({repo:"intel/app"}),source({intelOnly:true,isIntelOnly:false})])assert.equal(isIntelOnlySource(row),false);
 assert.equal(isIntelOnlySource(source({intelOnly:true})),true);
});
test("archived classification requires explicit consistent evidence, not release notes or errors",()=>{
 for(const row of [source({error:"deprecated API"}),source({releaseNotes:"fixed discontinued device support"}),source({archived:true,isArchived:false})])assert.equal(isDiscontinuedSource(row),false);
 assert.equal(isDiscontinuedSource(source({archived:true})),true);
 assert.equal(isDiscontinuedSource(source({upstreamDiscontinued:true})),true);
 const rows=[source({id:"one",archived:true}),source({id:"two",error:"archived repository"})];
 assert.equal(getApplicationCounts(rows).discontinued,filterApplications(rows,{discontinued:true}).length);
});
