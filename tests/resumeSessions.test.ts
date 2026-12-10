import {test} from "node:test";
import assert from "node:assert/strict";
import {parseResumeSessions} from "../src/lib/resumeSessions.ts";
test("resume records reject expired, future, malformed and prototype identities",()=>{
  const now=1000000000;
  const valid={wasRunning:true,targetVersion:"2.0",savedAt:now-1000,launchPath:"C:/Apps/Test.exe"};
  const input={valid,stale:{...valid,savedAt:now-86400001},future:{...valid,savedAt:now+1},invalid:{...valid,launchPath:"x\u0000y"},empty:{...valid,targetVersion:""},notRunning:{...valid,wasRunning:false},constructor:valid};
  const result=parseResumeSessions(JSON.stringify(input),now);
  assert.deepEqual(Object.keys(result),["valid"]);
  assert.deepEqual(result.valid,valid);
  assert.equal(Object.getPrototypeOf(result),null);
  assert.deepEqual(Object.keys(parseResumeSessions('{"__proto__":'+JSON.stringify(valid)+'}',now)),[]);
  assert.deepEqual(Object.keys(parseResumeSessions("broken",now)),[]);
});
