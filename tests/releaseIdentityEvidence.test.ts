import {test} from "node:test";
import assert from "node:assert/strict";
import {uniquePublishedReleases,validReleaseFlags,publishedReleaseRows} from "../src/lib/releaseIdentityEvidence.ts";
test("release identity is exact, unique and published",()=>{
 const unique={tag_name:"v1"};
 const rows=[unique,{tag_name:"v2"},{tag_name:"v2",draft:true},{tag_name:"v3",draft:true},{tag_name:".."},{tag_name:"bad\n"},{tag_name:"v1+build"}];
 assert.deepEqual(uniquePublishedReleases(rows,row=>row),[unique,rows.at(-1)]);
 assert.deepEqual(uniquePublishedReleases([{tag_name:"V1"},{tag_name:"v1"}],row=>row),[{tag_name:"V1"},{tag_name:"v1"}]);
});
test("malformed publication metadata is not interpreted as a published stable release",()=>{
 for(const bad of [{draft:"true"},{draft:1},{prerelease:"false"},{prerelease:{}}])assert.equal(validReleaseFlags(bad),false);
 assert.equal(validReleaseFlags({draft:false,prerelease:null}),true);
});

test("malformed publication rows retain exact tag ambiguity without invoking provider normalization",()=>{
 const a={tag_name:"v2",draft:false},b={tag_name:"v2",draft:"invalid"},older={tag_name:"v1",draft:false};
 const result=publishedReleaseRows([a,b,older],raw=>{assert.notEqual(raw,b);return {tag_name:String(raw.tag_name),draft:raw.draft===true};});
 assert.deepEqual(result.map(item=>item.raw),[older]);
});
