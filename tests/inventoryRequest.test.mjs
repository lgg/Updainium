import test from "node:test";
import assert from "node:assert/strict";
import {inventoryResponseAllowed} from "../src/lib/inventoryRequest.ts";
test("cancelled or superseded inventory responses never become selectable",()=>{
 assert.equal(inventoryResponseAllowed("scan","scan",false,false),true);
 assert.equal(inventoryResponseAllowed("scan","scan",true,false),false);
 assert.equal(inventoryResponseAllowed("next","scan",false,false),false);
 assert.equal(inventoryResponseAllowed(null,"scan",false,false),false);
 assert.equal(inventoryResponseAllowed("scan","scan",false,true),false);
});

test("native cancellation or malformed cancellation evidence cannot authorize a discovery result",()=>{
 for(const value of [true,undefined,null,0,"false",{}])assert.equal(inventoryResponseAllowed("scan","scan",false,false,value),false);
 assert.equal(inventoryResponseAllowed("scan","scan",false,false,false),true);
 assert.equal(inventoryResponseAllowed("scan","scan",true,false,false),false);
});
