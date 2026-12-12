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
