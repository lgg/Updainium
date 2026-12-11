import test from "node:test";
import assert from "node:assert/strict";
import {watchForInstalledVersion,confirmedInstallReadback,checkInstalledFlow,getInstalledVersion,applyDetectedVersion,applyManualVersion} from "../src/lib/installedDetection.ts";
const source={id:"a",repo:"github.com/a/b",appIdentifier:"app",version:"2.0.0"};
test("an update watcher waits for the intended version rather than accepting an older installation",async()=>{
  const versions=["1.0.0","1.0.0","2.0.0"];let calls=0;
  const result=await watchForInstalledVersion(source,{invoke:async()=>versions[calls++],expectedVersion:"2.0.0",attempts:3,sleep:async()=>{}});
  assert.equal(result.installedVersion,"2.0.0");assert.equal(result.attempts,3);
  const old=await watchForInstalledVersion(source,{invoke:async()=>"1.0.0",expectedVersion:"2.0.0",attempts:2,sleep:async()=>{}});
  assert.equal(old.detected,false);
});
test("a cancelled detection does not commit a late successful result",async()=>{
  let cancelled=false;
  const result=await watchForInstalledVersion(source,{invoke:async()=>{cancelled=true;return "2.0.0";},expectedVersion:"2.0.0",isCancelled:()=>cancelled,attempts:1});
  assert.equal(result.detected,false);assert.equal(result.cancelled,true);
});

test("name-only discovery yields a suggestion, never a confirmed installation or binding",async()=>{
 const candidate={...source,repo:"github.com/a/example",assetName:"unrelated-2.0.0.msi",appIdentifier:undefined};
 const calls=[];
 const result=await watchForInstalledVersion(candidate,{invoke:async(command,args)=>{calls.push([command,args]);return command==="identify_installed_app_identifier"?"other.id":"2.0.0";},expectedVersion:"2.0.0",attempts:1});
 assert.equal(result.detected,false);assert.equal(result.source.appIdentifier,undefined);assert.equal(result.installedVersion,null);
 assert.deepEqual(result.suggestion,{identifier:"other.id",version:"2.0.0"});
 assert.deepEqual(calls[0],["identify_installed_app_identifier",{appName:"example"}]);
});
test("different name suggestions or a mismatched version do not identify an installation",async()=>{
 const candidate={...source,appIdentifier:undefined};
 const result=await watchForInstalledVersion(candidate,{appNames:["alpha","beta"],invoke:async(command,args)=>{assert.equal(command,"identify_installed_app_identifier");return args.appName;},expectedVersion:"2.0.0",attempts:1});
 assert.equal(result.detected,false);assert.equal(result.suggestion,undefined);
 const old=await watchForInstalledVersion(candidate,{appNames:["alpha"],invoke:async command=>command==="identify_installed_app_identifier"?"old":"1.0.0",expectedVersion:"2.0.0",attempts:1});
 assert.equal(old.suggestion,undefined);
});

test("an already known version does not replace a fresh post-installer observation",async()=>{
 const candidate={...source,lastKnownInstalledVersion:"2.0.0",installedVersionSource:"detected"};
 let calls=0;
 const result=await watchForInstalledVersion(candidate,{invoke:async()=>{calls++;return null;},expectedVersion:"2.0.0",attempts:2,sleep:async()=>{}});
 assert.equal(calls,2);
 assert.equal(result.detected,false);
 assert.equal(result.installedVersion,null);
});
test("an unsuccessful installation observation exposes the last native detection error",async()=>{
 const result=await watchForInstalledVersion(source,{invoke:async()=>{throw Error("registry unavailable");},expectedVersion:"2.0.0",attempts:2,sleep:async()=>{}});
 assert.equal(result.detected,false);
 assert.equal(result.attempts,2);
 assert.equal(result.error,"registry unavailable");
});

test("installer completion requires fresh authoritative read-back rather than watcher result",()=>{
 assert.equal(confirmedInstallReadback("2.0.0","2.0.0",100,false),true);
 assert.equal(confirmedInstallReadback("2.0.0","2.0.0",undefined,false),false);
 assert.equal(confirmedInstallReadback("2.0.0","2.0.0",100,true),false);
 assert.equal(confirmedInstallReadback("1.0.0","2.0.0",100,false),false);
 assert.equal(confirmedInstallReadback(null,"2.0.0",100,false),false);
});

test("registered app with blank native version is unknown, not a successful absence",async()=>{
 const unknown=await checkInstalledFlow(source,{invoke:async()=>""});
 assert.equal(unknown.ok,false);
 assert.equal(unknown.detected,false);
 assert.match(unknown.error,/no usable version/);
 const absent=await checkInstalledFlow(source,{invoke:async()=>null});
 assert.equal(absent.ok,true);
 assert.equal(absent.installedVersion,null);
});

test("malformed reported native versions never become detected state",async()=>{
 for(const bad of ["v2\n0","x".repeat(1025)]){
  const check=await checkInstalledFlow(source,{invoke:async()=>bad});
  assert.equal(check.ok,false);
  const watch=await watchForInstalledVersion(source,{invoke:async()=>bad,attempts:1});
  assert.equal(watch.detected,false);
  assert.match(watch.error,/no usable version/);
 }
});

test("unknown native observation retains last-known display but confirmed absence clears it",()=>{
 const cached={...source,lastKnownInstalledVersion:"1.0",installedVersionSource:"detected"};
 assert.equal(getInstalledVersion(cached,undefined),"1.0");
 assert.equal(getInstalledVersion(cached,null),null);
 assert.equal(applyDetectedVersion(cached,"\n2.0"),cached);
 assert.equal(applyManualVersion(cached,"2.0\n"),cached);
});
