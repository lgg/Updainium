import {test} from "node:test";
import assert from "node:assert/strict";
import {nativeDisplayVersion,nativeVersionValid,nativeOperationVersionValid} from "../src/lib/nativeVersionEvidence.ts";
test("native version comparison retains exact bounded display text",()=>{
  for(const value of ["1.2,345","2:1.0-2","1.0 β","release/1.2","latest"]){assert.equal(nativeDisplayVersion(value),true);assert.equal(nativeOperationVersionValid(value,false),true);}
  for(const value of [""," 1","1 ","1\n2","a\u0080b","é".repeat(129),null,1])assert.equal(nativeDisplayVersion(value),false);
});
test("command versions remain narrow and reject option-shaped or compound values",()=>{
  for(const value of ["1.2,345","--force","1;2","1.0 β","release/1.2","1\n2"]){assert.equal(nativeVersionValid(value),false);assert.equal(nativeOperationVersionValid(value,true),false);}
  for(const value of ["2:1.0-2","1.0~rc1+vendor","v1.2.3"])assert.equal(nativeVersionValid(value),true);
});

test("native display versions reject unpaired Unicode surrogates",()=>{
 assert.equal(nativeDisplayVersion("1\ud800"),false);
 assert.equal(nativeDisplayVersion("1\udc00"),false);
});
