import {execFileSync,spawnSync} from "node:child_process";
import {mkdtempSync,readFileSync,rmSync,writeFileSync,existsSync,chmodSync} from "node:fs";
import {tmpdir} from "node:os";
import {join,resolve} from "node:path";
import assert from "node:assert/strict";
const exe=process.argv[2]?resolve(process.argv[2]):resolve("src-tauri/target/release",process.platform==="win32"?"updainium-cli.exe":"updainium-cli");
const dir=mkdtempSync(join(tmpdir(),"updainium-cli-smoke-"));
try {
  const env={...process.env,UPDAINIUM_CONFIG_DIR:dir};
  const run=(...args)=>execFileSync(exe,args,{env,encoding:"utf8",timeout:10000}).trim();
  assert.equal(run("--version"),JSON.parse(readFileSync("package.json","utf8")).version);
  const capabilities=JSON.parse(run("capabilities","--json"));assert.equal(capabilities.apiVersion,1);
  assert.ok(capabilities.readOnly.includes("managers"));
  const catalog=JSON.parse(run("list","--json"));assert.equal(catalog.state,"missing");assert.deepEqual(catalog.apps,[]);
  const managers=JSON.parse(run("managers","--json"));assert.equal(managers.managerContractVersion,1);assert.ok(Array.isArray(managers.managers));assert.ok(managers.managers.every(row=>row.enabled===false));
  const manager=managers.managers.find(row=>row.platformSupported);
  assert.ok(manager,"Expected a native manager for this platform");
  const denied=spawnSync(exe,["manager-installed",manager.id],{env,encoding:"utf8",timeout:10000});
  assert.equal(denied.status,4);assert.match(denied.stderr,/disabled/i);assert.equal(denied.stdout.trim(),"");
  assert.ok(!existsSync(join(dir,"settings.json")),"Read-only queries created a catalog");
  const now=Date.now();
  writeFileSync(join(dir,"settings.json"),JSON.stringify({version:1,sources:[{
    id:"test-id",repo:"github.com/example/app",url:"https://github.com/example/app",version:"v2",assetUrl:"https://example.com/secret-token",launchEnvironment:"TOKEN=secret-token",
    externalStatus:{installedVersion:"v1",latestVersion:"v2",releaseCheckedAt:now,installedCheckedAt:now,releaseSucceeded:true,updateState:"update-available"}
  }]}));
  const updates=JSON.parse(run("updates","--json"));assert.equal(updates.updateCount,1);assert.equal(updates.apps[0].id,"test-id");
  assert.ok(!JSON.stringify(updates).includes("secret-token"));
  assert.deepEqual(JSON.parse(run("status","--json")).apps,[]);
  if(process.platform!=="win32"){
    const stub=join(dir,"gui-stub"),capture=join(dir,"capture");
    writeFileSync(stub,'#!/bin/sh\nprintf "%s" "$1" > "$UPDAINIUM_TEST_CAPTURE.tmp"\nmv "$UPDAINIUM_TEST_CAPTURE.tmp" "$UPDAINIUM_TEST_CAPTURE"\n');
    chmodSync(stub,0o700);
    const query="т space + &";
    execFileSync(exe,["search",query],{env:{...env,UPDAINIUM_GUI:stub,UPDAINIUM_TEST_CAPTURE:capture},timeout:10000});
    for(let i=0;i<100&&!existsSync(capture);i++)await new Promise(resolve=>setTimeout(resolve,50));
    assert.ok(existsSync(capture),"GUI stub did not receive the action");
    const uri=new URL(readFileSync(capture,"utf8"));
    assert.equal(uri.protocol,"updainium:");assert.equal(uri.hostname,"action");assert.equal(uri.pathname,"/search");assert.equal(uri.searchParams.get("q"),query);
  }
}finally{rmSync(dir,{recursive:true,force:true});}
