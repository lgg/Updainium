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


import {satisfiesEngine,compatiblePluginManifest} from "../src/lib/pluginContract.ts";
test("engine compatibility supports bounded single-comparator SemVer and rejects malformed requirements",()=>{
  for(const [app,requirement,expected] of [
    ["2.0.1","^2.0",true],["2.1.0","^2.0",true],["3.0.0","^2.0",false],
    ["0.2.9","^0.2.3",true],["0.3.0","^0.2.3",false],["0.0.4","^0.0.3",false],
    ["0.1.0","^0",true],["0.1.0","^0.0",false],
    ["2.9.9","~2",true],["2.1.0","~2.0",false],["2.0.8","2.0",true],
    ["2.0.1","<2.1",true],["2.0.1",">2.0",false],["2.0.9","<=2.0",true],
    ["2.0.1","2.0.1+build",true],["2.0.1-beta.2","^2.0.1-beta.1",true],
    ["2.0.1-beta.2",">=2.0",false],["2.0.1-beta.2","*",false],
    ["2.0.1","^2.0 garbage",false],["2.0.1","2.0.1 || 3.0",false],
    ["0.0.0","invalid",false],["2.0.1","",false],["2.0.1",false,false],
    ["2.9007199254740993.0",">2.9007199254740992.0",true],
  ])assert.equal(satisfiesEngine(app,requirement),expected,app+" "+requirement);
  assert.equal(compatiblePluginManifest({id:"test",engines:{updainium:0}},"2.0.1"),false);
  assert.equal(compatiblePluginManifest({id:"test",engines:[]},"2.0.1"),false);
  assert.equal(compatiblePluginManifest({id:"test"},"2.0.1"),true);
  for(const path of ["CON .js","COM0.js","CONIN$.js","x/a?.js","x/a<.js"])assert.throws(()=>pluginRelativePath(path),path);
});

import {activateContributions} from "../src/lib/pluginContract.ts";
test("malformed manifest contribution shapes fail before loading",()=>{
  for(const manifest of [{main:"../main.js"},{main:null},{contributes:[]},{contributes:{providers:"provider.js"}},{contributes:{commands:{}}},{contributes:{keybindings:"keys.json"}}])assert.equal(compatiblePluginManifest({id:"test",...manifest},"2.0.1"),false);
  assert.equal(compatiblePluginManifest({id:"test",main:"index.js",contributes:{providers:["p.js"],commands:[],keybindings:{"test":"ctrl+t"}}},"2.0.1"),true);
});
test("failed activation rolls back every registration despite failing cleanup",async()=>{
  const base=registerCommand({id:"audit-rollback",title:"Base",run:()=>{}});const order=[];
  try{
    await assert.rejects(activateContributions(async disposers=>{
      disposers.push(registerCommand({id:"audit-rollback",title:"Override",run:()=>{}}));
      disposers.push(()=>{order.push("last");throw Error("cleanup");});
      disposers.push(()=>order.push("first"));
      throw Error("activate");
    }),e=>e instanceof AggregateError&&e.errors.length===2);
    assert.deepEqual(order,["first","last"]);
    assert.equal(listCommands().find(c=>c.id==="audit-rollback").title,"Base");
  }finally{base();}
});

import {pluginDirectoryEntries} from "../src/lib/pluginContract.ts";
test("plugin discovery excludes symbolic links, malformed paths and non-plugin files",()=>{
 const file=name=>({name,isDirectory:false,isFile:true,isSymlink:false});
 const dir=name=>({name,isDirectory:true,isFile:false,isSymlink:false});
 assert.deepEqual(pluginDirectoryEntries([file("z.js"),dir("b"),file("a.js"),file("note.txt"),file("../bad.js"),{...file("alias.js"),isSymlink:true},dir("CON")]).map(row=>row.name),["a.js","b","z.js"]);
 assert.throws(()=>pluginDirectoryEntries(Array(1025).fill(file("a.js"))));
 assert.equal(compatiblePluginManifest({id:"test\n"},"2.0.1"),false);
 assert.equal(satisfiesEngine("2.0.1\n","*"),false);
});
