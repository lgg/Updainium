import test from "node:test";
import assert from "node:assert/strict";
import {needsVerifiedPrefetch} from "../src/lib/updateSchedule.ts";
test("background prefetch skips existing verified assets and never retries a known checksum failure",()=>{
  const source={id:"app",assetUrl:"https://example.com/app.zip",sha256:"a".repeat(64),releaseCheckSucceeded:true};
  assert.equal(needsVerifiedPrefetch(source),true);
  assert.equal(needsVerifiedPrefetch({...source,downloadPath:"/cache/app.zip",hashVerified:true,downloadedSha256:source.sha256}),false);
  assert.equal(needsVerifiedPrefetch({...source,verificationStatus:"failed"}),false);
  assert.equal(needsVerifiedPrefetch({...source,releaseCheckSucceeded:false}),false);
  assert.equal(needsVerifiedPrefetch({...source,sha256:undefined}),false);
});


test("background prefetch never downloads tracking-only or delegated applications",()=>{
  const source={id:"app",assetUrl:"https://example.com/app.zip",sha256:"a".repeat(64),releaseCheckSucceeded:true};
  assert.equal(needsVerifiedPrefetch({...source,trackingOnly:true}),false);
  assert.equal(needsVerifiedPrefetch({...source,updateAuthority:"vendor"}),false);
  assert.equal(needsVerifiedPrefetch({...source,packageIdentity:{manager:"winget"}}),false);
});

test("malformed checksum or source binding cannot start background transfer",()=>{
 const source={id:"app",assetUrl:"https://example.com/app.zip",sha256:"a".repeat(64),releaseCheckSucceeded:true};
 for(const patch of [{id:"bad\n"},{sha256:42},{sha256:source.sha256+"\n"},{assetUrl:42},{trackingOnly:"false"},{hashVerified:"true"},{packageIdentity:null}])assert.equal(needsVerifiedPrefetch({...source,...patch}),false);
 assert.equal(needsVerifiedPrefetch({...source,downloadPath:"/cache/app.zip",hashVerified:true,downloadedSha256:42}),true);
});
