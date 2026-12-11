import test from "node:test";
import assert from "node:assert/strict";
import {pluginRelativePath} from "../src/lib/pluginContract.ts";
import {registerCommand,listCommands,executeCommand} from "../src/lib/commands.ts";
test("manifest paths remain relative and portable",()=>{
  assert.equal(pluginRelativePath("src/entry.mjs"),"src/entry.mjs");
  for(const path of ["../entry.js","/entry.js","C:/entry.js","a\\entry.js","a//entry.js","a/../entry.js","con.js","a/file.txt","a. /entry.js"])assert.throws(()=>pluginRelativePath(path),path);
});
test("command registration disposal restores exactly the previous registration",async()=>{
  const results=[];const a={id:"audit-test",title:"A",run:()=>results.push("a")},b={id:"audit-test",title:"B",run:()=>results.push("b")};
  const disposeA=registerCommand(a),disposeB=registerCommand(b),disposeA2=registerCommand(a);
  try{disposeA();await executeCommand("audit-test");disposeA2();await executeCommand("audit-test");assert.deepEqual(results,["a","b"]);}finally{disposeA();disposeA2();disposeB();}
  assert.equal(listCommands().some(c=>c.id==="audit-test"),false);
});
