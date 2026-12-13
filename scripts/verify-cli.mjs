import {execFileSync,spawnSync} from "node:child_process";
import {mkdtempSync,readFileSync,rmSync,writeFileSync,existsSync,chmodSync} from "node:fs";
import {tmpdir} from "node:os";
import {join,resolve} from "node:path";
import assert from "node:assert/strict";
const exe=process.argv[2]?resolve(process.argv[2]):resolve("src-tauri/target/release",process.platform==="win32"?"updainium-cli.exe":"updainium-cli");
const dir=mkdtempSync(join(tmpdir(),"updainium-cli-smoke-"));
try {
  const env={...process.env,UPDAINIUM_CONFIG_DIR:dir};
  const run=(...args)=>execFileSync(exe,args,{env,encoding:"utf8",timeout:10000,maxBuffer:40*1024*1024}).trim();
  assert.equal(run("--version"),JSON.parse(readFileSync("package.json","utf8")).version);
  const notices=run("--licenses");assert.match(notices,/GNU GENERAL PUBLIC LICENSE/);assert.match(notices,/Mozilla Public License Version 2\.0/);
  const capabilities=JSON.parse(run("capabilities","--json"));assert.equal(capabilities.apiVersion,1);
  assert.equal(capabilities.portable,true);
  assert.deepEqual(capabilities.portableFormats,process.platform==="win32"?["zip","standalone-exe"]:process.platform==="darwin"?["zip-app","dmg-app"]:["appimage","zip","tar.gz"]);
  assert.equal(capabilities.liveCheck.command,"check");assert.equal(capabilities.liveCheck.installs,false);assert.deepEqual(capabilities.liveCheck.scopes,["all","favorites","id"]);assert.equal(capabilities.automationTick.requiresOwnedScheduler,true);
  assert.ok(capabilities.readOnly.includes("managers"));assert.ok(capabilities.readOnly.includes("history"));assert.ok(capabilities.interactive.includes("release-history"));assert.ok(capabilities.interactive.includes("release-review"));
  for(const action of ["queue-review","queue-pause","queue-resume","queue-cancel","queue-skip","migration-review"])assert.ok(capabilities.interactive.includes(action),action);
  for(const action of ["queue-pause","queue-resume","queue-cancel","queue-skip"])assert.ok(capabilities.requiresConfirmation.includes(action),action);
  for(const args of [["queue-pause","--id","app"],["queue-skip"],["migration-review","--id","../bad"]])assert.equal(spawnSync(exe,args,{env,encoding:"utf8",timeout:10000}).status,2);
  const catalog=JSON.parse(run("list","--json"));assert.equal(catalog.state,"missing");assert.deepEqual(catalog.apps,[]);
  const managers=JSON.parse(run("managers","--json"));assert.equal(managers.managerContractVersion,1);assert.ok(Array.isArray(managers.managers));assert.ok(managers.managers.every(row=>row.enabled===false));
  const manager=managers.managers.find(row=>row.platformSupported);
  assert.ok(manager,"Expected a native manager for this platform");
  const denied=spawnSync(exe,["manager-installed",manager.id],{env,encoding:"utf8",timeout:10000});
  assert.equal(denied.status,4);assert.match(denied.stderr,/read-only/i);assert.equal(denied.stdout.trim(),"");
  const liveDenied=spawnSync(exe,["check","--all","--json"],{env,encoding:"utf8",timeout:10000});
  assert.equal(liveDenied.status,4);assert.equal(JSON.parse(liveDenied.stdout).reason,"read-only-override");
  assert.ok(!existsSync(join(dir,"settings.json")),"Read-only queries created a catalog");
  assert.equal(JSON.parse(run("history","--json")).state,"missing");
  const now=Date.now();
  writeFileSync(join(dir,"settings.json"),JSON.stringify({version:1,sources:[{
    id:"test-id",repo:"github.com/example/app",url:"https://github.com/example/app",version:"v2",assetUrl:"https://example.com/secret-token",launchEnvironment:"TOKEN=secret-token",
    externalStatus:{installedVersion:"v1",latestVersion:"v2",releaseCheckedAt:now,installedCheckedAt:now,releaseSucceeded:true,updateState:"update-available"}
  }],plugins:{nativeManagers:[manager.id]},operationHistory:[{id:"event-1",sourceId:"test-id",operation:"update",outcome:"reconciliation-required",at:now,sourceRef:"private.example/secret-token",from:"v1",to:"v2",errorCode:"conflict"}]}));
  const stillDenied=spawnSync(exe,["manager-installed",manager.id],{env,encoding:"utf8",timeout:10000});
  assert.equal(stillDenied.status,4);assert.match(stillDenied.stderr,/read-only/i);
  const updates=JSON.parse(run("updates","--json"));assert.equal(updates.updateCount,1);assert.equal(updates.apps[0].id,"test-id");
  assert.ok(!JSON.stringify(updates).includes("secret-token"));
  assert.deepEqual(JSON.parse(run("status","--json")).apps,[]);
  const history=JSON.parse(run("history","--id","test-id","--json"));
  assert.equal(history.history[0].outcome,"reconciliation-required");
  assert.ok(!JSON.stringify(history).includes("secret-token"));
  assert.deepEqual(JSON.parse(run("history","--id","other","--json")).history,[]);
  const alias=join(dir,process.platform==="win32"?"cli-alias.exe":"cli-alias");
  if(process.platform!=="win32"){
    const {symlinkSync}=await import("node:fs");
    symlinkSync(exe,alias);
    const recursive=spawnSync(exe,["open"],{env:{...env,UPDAINIUM_GUI:alias},encoding:"utf8",timeout:10000});
    assert.equal(recursive.status,3,"CLI must not dispatch itself through an alias");
  }
  if(process.platform!=="win32"){
    const stub=join(dir,"gui-stub"),capture=join(dir,"capture");
    writeFileSync(stub,'#!/bin/sh\nprintf "%s" "$1" > "$UPDAINIUM_TEST_CAPTURE.tmp"\nmv "$UPDAINIUM_TEST_CAPTURE.tmp" "$UPDAINIUM_TEST_CAPTURE"\n');
    chmodSync(stub,0o700);
    const query="т space + &";
    const dispatched=spawnSync(exe,["search",query],{env:{...env,UPDAINIUM_GUI:stub,UPDAINIUM_TEST_CAPTURE:capture},encoding:"utf8",timeout:10000});
    assert.equal(dispatched.status,5);assert.deepEqual(JSON.parse(dispatched.stdout),{delivery:"dispatched-unconfirmed",operationCompleted:false});
    for(let i=0;i<100&&!existsSync(capture);i++)await new Promise(resolve=>setTimeout(resolve,50));
    assert.ok(existsSync(capture),"GUI stub did not receive the action");
    const uri=new URL(readFileSync(capture,"utf8"));
    assert.equal(uri.protocol,"updainium:");assert.equal(uri.hostname,"action");assert.equal(uri.pathname,"/search");assert.equal(uri.searchParams.get("q"),query);
  }
}finally{rmSync(dir,{recursive:true,force:true});}
