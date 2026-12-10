import test from "node:test";
import assert from "node:assert/strict";
import { createExternalConsumer, externalImportUrls, externalReleaseReview } from "../src/lib/externalActions.ts";
import { externalStatusFor } from "../src/lib/externalStatus.ts";

const action = (kind, payload = null) => ({ kind, payload });
test("cold start keeps queued actions until the library is ready, then drains in order", async () => {
  const queue = [{deliveryId:1, action:action("add","https://github.com/a/b")},{deliveryId:2, action:action("review","id")}];
  const delivered = [];
  let ready = false;
  const consumer = createExternalConsumer({
    peek: async () => queue[0] ?? null,
    ack: async id => { assert.equal(queue[0].deliveryId,id); queue.shift(); },
    dispatch: async a => { if (!ready) return false; delivered.push(a.kind); return true; },
    onError: assert.fail,
  });
  await consumer.wake();
  assert.equal(queue.length,2);
  ready = true;
  await Promise.all([consumer.wake(),consumer.wake(),consumer.wake()]);
  assert.deepEqual(delivered,["add","review"]);
  assert.equal(queue.length,0);
});
test("duplicate wake events do not duplicate dispatch; a failed ack can be retried", async () => {
  const queue = [{deliveryId:1,action:action("open")},{deliveryId:2,action:action("open")}];
  let deliveries=0, fail=true, errors=0;
  const consumer=createExternalConsumer({
    peek: async()=>queue[0]??null,
    ack: async()=>{if(fail){fail=false;throw Error("ack");}queue.shift();},
    dispatch: async()=>{deliveries++;return true;},
    onError: ()=>{errors++;},
  });
  await consumer.wake();
  assert.equal(errors,1);
  await consumer.wake();
  assert.equal(deliveries,2);
  assert.equal(queue.length,0);
});
test("legacy import exposes only repository URLs and rejects malformed or secret-bearing URLs",()=>{
  assert.deepEqual(externalImportUrls(action("app",JSON.stringify({url:"https://github.com/a/b",launchEnvironment:"TOKEN=x",portableDirectory:"C:\\temp"}))),["https://github.com/a/b"]);
  for(const url of ["https://user:token@github.com/a/b","https://github.com/a/b?token=secret","file:///tmp/x","https://github.com/a"]) {
    assert.throws(()=>externalImportUrls(action("apps",JSON.stringify([{url}]))));
  }
});
test("external status distinguishes missing and unknown versions",()=>{
  const base={id:"id",repo:"github.com/a/b",url:"https://github.com/a/b",version:"v2",assetName:"",assetUrl:"",error:"",checkedAt:new Date(100).toISOString(),releaseCheckSucceeded:true};
  assert.equal(externalStatusFor(base,100,"v1",100).updateState,"update-available");
  assert.equal(externalStatusFor(base,100,"v2",100).updateState,"up-to-date");
  assert.equal(externalStatusFor(base,100,null,100).updateState,"not-installed");
  assert.equal(externalStatusFor(base,undefined,undefined,100).updateState,"unknown");
  assert.equal(externalStatusFor({...base,releaseCheckSucceeded:false},100,"v2",100).updateState,"unknown");
  assert.equal(externalStatusFor({...base,version:"nightly"},100,"v2",100).updateState,"unknown");
});

test("native absence requires an actual observation, independent of release metadata",()=>{
  const source={id:"app",repo:"winget/Git.Git",version:"",checkedAt:"",releaseCheckSucceeded:false,packageIdentity:{manager:"winget",id:"Git.Git",scope:"user",source:"winget"}};
  assert.equal(externalStatusFor(source,undefined,null).updateState,"unknown");
  assert.equal(externalStatusFor(source,100,null,100).updateState,"not-installed");
  assert.equal(externalStatusFor({...source,version:"2",releaseCheckSucceeded:true},undefined,"1").updateState,"unknown");
});

test("a newer installed version must not be reported as equal to an older release",()=>{
  const base={id:"id",repo:"github.com/a/b",url:"https://github.com/a/b",version:"v2",assetName:"",assetUrl:"",error:"",checkedAt:new Date(100).toISOString(),releaseCheckSucceeded:true};
  assert.equal(externalStatusFor(base,100,"v3",100).updateState,"unknown");
});

test("external exact release review accepts only an opaque ID and tag",()=>{
  assert.deepEqual(externalReleaseReview(JSON.stringify({id:"app-1",tag:"release/版本+1"})),{id:"app-1",tag:"release/版本+1"});
  for(const value of [null,{id:"../x",tag:"v1"},{id:"app",tag:".."},{id:"app",tag:"v1\n"},{id:"app",tag:"v1",url:"https://evil.example/a"}]){
    assert.throws(()=>externalReleaseReview(JSON.stringify(value)));
  }
});
