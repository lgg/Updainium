import test from "node:test";
import assert from "node:assert/strict";
import {managedReviewKey,reviewedLeftovers,isSelectableLeftover,cleanupSelectionLimit} from "../src/lib/managedReview.ts";
const source={id:"app",url:"https://github.com/a/b",portableDirectory:"/home/user/app"};
test("review invalidates changed source, location, consent and operation target",()=>{
 const key=managedReviewKey(source,"startup");
 assert.equal(key,managedReviewKey({...source},"startup"));
 for(const changed of [{id:"other"},{url:"https://github.com/a/c"},{portableDirectory:"/home/user/new"},{trackingOnly:true},{packageIdentity:{id:"pkg"}},{appIdentifier:"other"},{launchArguments:"--other"},{launchEnvironment:"VAR=other"}]){
  assert.notEqual(key,managedReviewKey({...source,...changed},"startup"));
 }
 assert.notEqual(key,managedReviewKey(source,"desktop"));
});
test("cleanup selection must match the complete, exact and unambiguous review",()=>{
 const row={path:"a",kind:"managed-shortcut",location:"desktop",revision:"a".repeat(64)};
 const retired={path:"b",kind:"managed-retired-package",location:"retired:abc",revision:"b".repeat(64)};
 const protectedRow={...row,kind:"protected-data",location:"protected"};
 const changed={...row,revision:"bad",location:"changed"};
 const rows=[row,retired,protectedRow,changed];
 assert.deepEqual(reviewedLeftovers(rows,["desktop","retired:abc"],true),[row,retired]);
 for(const ids of [[],["protected"],["changed"],["desktop","missing"],["desktop","desktop"],Array.from({length:cleanupSelectionLimit+1},(_,i)=>String(i))])assert.deepEqual(reviewedLeftovers(rows,ids,true),[]);
 assert.deepEqual(reviewedLeftovers(rows,["desktop"],false),[]);
 assert.deepEqual(reviewedLeftovers([...rows,{...row,path:"different"}],["desktop"],true),[]);
 assert.equal(isSelectableLeftover({...row,reason:"protected"}),false);
});
