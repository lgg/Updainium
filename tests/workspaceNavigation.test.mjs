import test from "node:test";
import assert from "node:assert/strict";
import {mayNavigateOwnedTransfer} from "../src/lib/workspaceNavigation.ts";
test("owned transfer can continue across internal navigation",()=>{
 assert.equal(mayNavigateOwnedTransfer({ownedTransfer:true,reviewOpen:false,conflictingMutation:false}),true);
});
test("review, independent mutation and absent transfer never grant exception",()=>{
 for(const state of [
  {ownedTransfer:true,reviewOpen:true,conflictingMutation:false},
  {ownedTransfer:true,reviewOpen:false,conflictingMutation:true},
  {ownedTransfer:false,reviewOpen:false,conflictingMutation:false}
 ])assert.equal(mayNavigateOwnedTransfer(state),false);
});
