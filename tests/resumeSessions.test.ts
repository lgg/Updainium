import {test} from "node:test";
import assert from "node:assert/strict";
import {parseResumeSessions,resumeMatches} from "../src/lib/resumeSessions.ts";
test("resume records reject expired, future, malformed and prototype identities",()=>{
  const now=1000000000;
  const valid={wasRunning:true,sourceUrl:"https://github.com/a/b",appIdentifier:"example.app",targetVersion:"2.0",savedAt:now-1000,launchPath:"C:/Apps/Test.exe"};
  const input={valid,stale:{...valid,savedAt:now-86400001},future:{...valid,savedAt:now+1},invalid:{...valid,launchPath:"x\u0000y"},empty:{...valid,targetVersion:""},notRunning:{...valid,wasRunning:false},constructor:valid};
  const result=parseResumeSessions(JSON.stringify(input),now);
  assert.deepEqual(Object.keys(result),["valid"]);
  assert.deepEqual(result.valid,valid);
  assert.equal(Object.getPrototypeOf(result),null);
  assert.deepEqual(Object.keys(parseResumeSessions('{"__proto__":'+JSON.stringify(valid)+'}',now)),[]);
  assert.deepEqual(Object.keys(parseResumeSessions("broken",now)),[]);
});

test("resume consent belongs to the exact ordinary installation and legacy records are inert",()=>{
 const now=1000000000;
 const session={wasRunning:true,sourceUrl:"https://github.com/a/b",appIdentifier:"example.app",targetVersion:"2",savedAt:now};
 const source={url:session.sourceUrl,appIdentifier:session.appIdentifier};
 assert.equal(resumeMatches(session,source),true);
 for(const patch of [{url:"https://github.com/a/c"},{appIdentifier:"other"},{trackingOnly:true},{portableDirectory:"C:/App"},{packageIdentity:{id:"example.app"}}])assert.equal(resumeMatches(session,{...source,...patch}),false);
 assert.deepEqual(Object.keys(parseResumeSessions(JSON.stringify({old:{wasRunning:true,targetVersion:"2",savedAt:now}}),now)),[]);
});
