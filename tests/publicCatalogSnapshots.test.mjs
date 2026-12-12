import test from "node:test";
import assert from "node:assert/strict";
import {localSubscriptions,portableSubscriptions,MAX_SUBSCRIPTIONS} from "../src/lib/sharedCatalog.ts";
function row(i){
 const catalog={format:"updainium-catalog",version:1,id:"feed-"+i,name:"Feed",description:"",author:"Author",collections:[],
 apps:Array.from({length:300},(_,j)=>({id:"app-"+j,name:"App",description:"x".repeat(900),tags:[],variants:[{id:"release",platform:"any",arch:"any",provider:"github",url:"https://github.com/a/app-"+j}]}))};
 return {location:{kind:"public",url:"https://example.com/feed-"+i+".json"},catalog,catalogId:catalog.id,paused:true,intervalHours:24};
}
test("every supported public subscription retains its own bounded snapshot after reload",()=>{
 const inputs=Array.from({length:MAX_SUBSCRIPTIONS},(_,i)=>row(i));
 const saved=localSubscriptions(inputs);
 assert.equal(saved.length,MAX_SUBSCRIPTIONS);
 assert.ok(saved.every(r=>r.catalog?.apps.length===300));
 assert.deepEqual(localSubscriptions(JSON.parse(JSON.stringify(saved))),saved);
 assert.ok(portableSubscriptions(saved).every(r=>!Object.hasOwn(r,"catalog")));
});
