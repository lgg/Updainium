import test from "node:test";
import assert from "node:assert/strict";
import {reviewedPrimaryAction} from "../src/lib/libraryStatus.ts";
test("a reviewed batch operation cannot silently switch action",()=>{
 for(const a of ["download","install","update","review"] as const)assert.equal(reviewedPrimaryAction(a,a,false),true);
 assert.equal(reviewedPrimaryAction("repair","repair",true),true);
 assert.equal(reviewedPrimaryAction("repair","repair",false),false);
 assert.equal(reviewedPrimaryAction("repair","update",true),false);
 assert.equal(reviewedPrimaryAction("update","repair",true),false);
 assert.equal(reviewedPrimaryAction("current","current",true),false);
 assert.equal(reviewedPrimaryAction(undefined,"install",false),false);
});
