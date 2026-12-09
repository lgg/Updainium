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
