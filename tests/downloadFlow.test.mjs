import test from "node:test";
import assert from "node:assert/strict";
import { downloadAndOpenFlow, createDownloadManager } from "../src/lib/downloadFlow.ts";

const source = {
  id: "source-1",
  repo: "github.com/owner/repo",
  url: "https://github.com/owner/repo",
  version: "1.2.3",
  assetName: "app-1.2.3.msi",
  assetUrl: "https://host/app.msi",
  checkedAt: "2026-11-16T00:00:00.000Z",
  error: "",
  sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
};

test("downloadAndOpenFlow downloads and opens the installer", async () => {
  const calls = [];
  const opened = [];
  const progress = [];

  const result = await downloadAndOpenFlow(source, {
    invoke: async (command, args) => {
      calls.push([command, args]);
      if (command === "download_release_asset_resilient") {
        return { path: "/tmp/app.msi", sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", verified: true };
      }
      throw new Error(`unexpected command ${command}`);
    },
    openPath: async (path) => {
      opened.push(path);
    },
    onProgress: (event) => progress.push(event.phase),
  });

  assert.equal(result.ok, true);
  assert.equal(result.source.downloadPath, "/tmp/app.msi");
  assert.equal(result.source.hashVerified, true);
  assert.deepEqual(opened, ["/tmp/app.msi"]);
  assert.deepEqual(progress, ["downloading", "opening"]);
  assert.equal(calls.length, 1);
});

test("downloadAndOpenFlow downloads and verifies before quitting a running app", async () => {
  const runningSource = { ...source, appIdentifier: "com.owner.app" };
  const commands = [];

  const result = await downloadAndOpenFlow(runningSource, {
    invoke: async (command, args) => {
      commands.push(command);
      if (command === "get_running_app_state") {
        return { running: true, launchPath: "/Applications/Repo.app", isSelf: false };
      }
      if (command === "quit_running_app") {
        return true;
      }
      if (command === "download_release_asset_resilient") {
        return { path: "/tmp/app.msi", sha256: source.sha256, verified: true };
      }
      throw new Error(`unexpected ${command}`);
    },
    openPath: async () => {},
    saveResumeSession: () => {},
    verifyArtifact: async()=>{commands.push("verifyArtifact");},
  });

  assert.equal(result.ok, true);
  assert.deepEqual(commands, ["download_release_asset_resilient", "verifyArtifact", "get_running_app_state", "quit_running_app"]);
});

test("downloadAndOpenFlow records a SHA-256 mismatch and does not open the installer", async () => {
  const opened = [];
  const result = await downloadAndOpenFlow(source, {
    invoke: async (command) => {
      if (command === "download_release_asset_resilient") {
        throw new Error("The downloaded file failed SHA-256 verification. Expected aaaa, got bbbb.");
      }
      throw new Error(`unexpected ${command}`);
    },
    openPath: async (path) => {
      opened.push(path);
    },
  });

  assert.equal(result.ok, false);
  assert.match(result.error ?? "", /Could not download the installer/);
  assert.equal(result.source.hashVerified, undefined);
  assert.deepEqual(opened, []);
});

test("downloadAndOpenFlow refuses to update Updainium itself automatically", async () => {
  const selfSource = { ...source, appIdentifier: "com.livrasand.updainium" };
  const result = await downloadAndOpenFlow(selfSource, {
    invoke: async (command) => {
      if(command==="download_release_asset_resilient")return {path:"/tmp/app.msi",sha256:source.sha256,verified:true};
      if (command === "get_running_app_state") {
        return { running: true, launchPath: null, isSelf: true };
      }
      throw new Error(`unexpected ${command}`);
    },
    openPath: async () => {},
  });

  assert.equal(result.ok, false);
  assert.match(result.error ?? "", /stays manual/);
});

test("downloadAndOpenFlow requires an asset URL", async () => {
  const result = await downloadAndOpenFlow({ ...source, assetUrl: "" }, {
    invoke: async () => {
      throw new Error("should not be called");
    },
    openPath: async () => {},
  });

  assert.equal(result.ok, false);
  assert.match(result.error ?? "", /no downloadable release asset/);
});

test("downloadAndOpenFlow asks the backend to remove the previous installer", async () => {
  let downloadArgs = null;

  const result = await downloadAndOpenFlow(
    { ...source, downloadPath: "/cache/app-1.2.2.msi" },
    {
      invoke: async (command, args) => {
        if (command === "download_release_asset_resilient") {
          downloadArgs = args;
          return {
            path: "/cache/app-1.2.3.msi",
            sha256: source.sha256,
            verified: true,
          };
        }
        throw new Error(`unexpected command ${command}`);
      },
      openPath: async () => {},
    },
  );

  assert.equal(result.ok, true);
  assert.equal(downloadArgs.sourceId, source.id);
  assert.equal(downloadArgs.previousPath, "/cache/app-1.2.2.msi");
});

test("DownloadManager pauses and resumes an active download", async () => {
  let finish,started;
  const ready=new Promise(resolve=>{started=resolve;});
  const manager=createDownloadManager({
    invoke:async command=>{
      if(command==="download_release_asset_resilient"){started();return new Promise(resolve=>{finish=resolve;});}
      if(["pause_download","resume_download","cancel_download"].includes(command))return true;
      assert.fail(command);
    },
    openPath:async()=>assert.fail("cancelled installer"),
  });
  const work=manager.downloadAndOpen(source);await ready;
  const states=[];
  const unsub=manager.onStatusChange((id,status)=>states.push(status));
  await manager.pause(source.id);
  assert.equal(manager.getState(source.id).status,"paused");
  await manager.resume(source.id);
  assert.equal(manager.getState(source.id).status,"downloading");
  await manager.cancel(source.id);
  assert.equal(manager.getState(source.id).status,"cancelling");
  assert.deepEqual(states,["paused","downloading","cancelling"]);
  unsub();finish({path:"/tmp/app.msi",sha256:source.sha256,verified:true});
  assert.equal((await work).ok,false);
});

test("external installer cannot be opened when the published digest is not verified", async () => {
  for (const downloaded of [
    {path:"/tmp/app.msi",sha256:source.sha256,verified:false},
    {path:"/tmp/app.msi",sha256:"b".repeat(64),verified:true},
  ]) {
    const manager=createDownloadManager({invoke:async()=>downloaded,openPath:async()=>assert.fail("Must not open")});
    const result=await manager.downloadAndOpen(source);
    assert.equal(result.ok,false);
    assert.equal(result.source.verificationStatus,"failed");
  }
});

test("cancel of another manager cannot remove a queued operation", async()=>{
  let finish, started;
  const ready=new Promise(resolve=>{started=resolve;});
  const first=createDownloadManager({invoke:async()=>new Promise(resolve=>{finish=resolve;started();}),openPath:async()=>{}});
  const second=createDownloadManager({invoke:async()=>({path:"/tmp/app.msi",sha256:source.sha256,verified:true}),openPath:async()=>{}});
  const other=createDownloadManager({invoke:async()=>assert.fail("Unexpected native command"),openPath:async()=>assert.fail()});
  const active=first.downloadAndOpen(source);
  // Wait for the native transfer to own the shared coordinator, rather than
  // assuming that the asynchronous preflight has completed in one microtask.
  await ready;
  const queued=second.downloadAndOpen({...source,id:"queued"});
  try {
    await other.cancel("queued");
  } finally {
    finish({path:"/tmp/app.msi",sha256:source.sha256,verified:true});
    await Promise.allSettled([active,queued]);
  }
  assert.equal((await active).ok,true);
  assert.equal((await queued).ok,true);
});

test("opening a completed download receives the exact integrity digest",async()=>{
  for(const published of [source.sha256,undefined]){
    const opened=[];
    const manager=createDownloadManager({invoke:async()=>({path:"/tmp/app.msi",sha256:source.sha256,verified:Boolean(published)}),openPath:async(...args)=>opened.push(args)});
    assert.equal((await manager.downloadAndOpen({...source,sha256:published})).ok,true);
    assert.equal(opened.length,1);
    const [path,digest,reviewedSource]=opened[0];
    assert.equal(path,"/tmp/app.msi");
    assert.equal(digest,source.sha256);
    assert.equal(reviewedSource.id,source.id);
    assert.equal(reviewedSource.downloadedSha256,source.sha256);
    assert.equal(reviewedSource.sha256,published);
    assert.equal(reviewedSource.hashVerified,published ? true : undefined);
  }
});

test("failed native pause, resume and cancel restore the prior state", async()=>{
  let finish,started,allow=false,nativeState="running";
  const ready=new Promise(resolve=>{started=resolve;});
  const manager=createDownloadManager({invoke:async command=>{
    if(command==="download_release_asset_resilient"){started();return new Promise(resolve=>{finish=resolve;});}
    if(command==="download_control_state")return nativeState;
    if(allow){nativeState=command==="pause_download"?"paused":command==="resume_download"?"running":"cancelled";return true;}
    throw Error("IPC unavailable");
  },openPath:async()=>assert.fail("cancelled installer")});
  const work=manager.downloadAndOpen(source);await ready;
  await manager.pause(source.id);
  assert.equal(manager.getState(source.id).status,"downloading");
  assert.equal(manager.getState(source.id).error,"IPC unavailable");
  allow=true;await manager.pause(source.id);allow=false;
  await manager.resume(source.id);
  assert.equal(manager.getState(source.id).status,"paused");
  await manager.cancel(source.id);
  assert.equal(manager.getState(source.id).status,"paused");
  allow=true;await manager.cancel(source.id);finish({path:"/tmp/app.msi",sha256:source.sha256,verified:true});
  assert.equal((await work).ok,false);
});

test("cancel during running-app detection does not close or install the app",async()=>{
  let resolveState,detectStarted;
  const detected=new Promise(resolve=>{detectStarted=resolve;});
  const calls=[];
  const manager=createDownloadManager({invoke:async command=>{
    calls.push(command);
    if(command==="download_release_asset_resilient")return {path:"/tmp/app.msi",sha256:source.sha256,verified:true};
    if(command==="get_running_app_state")return new Promise(resolve=>{resolveState=resolve;detectStarted();});
    if(command==="cancel_download")return;
    assert.fail("Unexpected command "+command);
  },openPath:async()=>assert.fail("Unexpected installer")});
  const pending=manager.downloadAndOpen({...source,appIdentifier:"com.owner.app"});
  await detected;
  await manager.cancel(source.id);
  resolveState({running:true,isSelf:false});
  assert.equal((await pending).ok,false);
  assert.equal(manager.getState(source.id).status,"idle");
  assert.deepEqual(calls,["download_release_asset_resilient","get_running_app_state"]);
});

test("an invalid backend integrity digest cannot open an unsigned installer",async()=>{
  const manager=createDownloadManager({invoke:async()=>({path:"/tmp/app.msi",sha256:"invalid",verified:false}),openPath:async()=>assert.fail("Must not open")});
  const result=await manager.downloadAndOpen({...source,sha256:undefined});
  assert.equal(result.ok,false);
  assert.equal(result.source.verificationStatus,"failed");
});

test("a rejected artifact must never close a running application",async()=>{
  const calls=[];
  const manager=createDownloadManager({invoke:async command=>{
    calls.push(command);
    if(command==="download_release_asset_resilient")return {path:"/tmp/app.msi",sha256:source.sha256,verified:true};
    assert.fail("Unexpected native command "+command);
  },verifyArtifact:async()=>{throw Error("Invalid signature");},openPath:async()=>assert.fail("Must not open")});
  const result=await manager.downloadAndOpen({...source,appIdentifier:"com.owner.app"});
  assert.equal(result.ok,false);
  assert.deepEqual(calls,["download_release_asset_resilient"]);
});

test("historical installation verifies the explicitly reviewed artifact rather than the latest release",async()=>{
  const seen=[];
  const manager=createDownloadManager({invoke:async()=>({path:"/tmp/old.msi",sha256:source.sha256,verified:true}),verifyArtifact:async(s,path,digest,historical)=>{seen.push([s.version,path,digest,historical]);},openPath:async()=>{}});
  assert.equal((await manager.downloadAndOpen({...source,version:"1.0.0"},{historical:true})).ok,true);
  assert.deepEqual(seen,[["1.0.0","/tmp/old.msi",source.sha256,true]]);
});

test("automatic portable update requires native read-back before success",async()=>{
  const managed={...source,portableDirectory:"C:/apps/a",portableExecutable:"a.exe"};
  for(const nativeResult of [{version:"1.0.0",executable:"a.exe"},{version:source.version,executable:null}]){
    const manager=createDownloadManager({installedVersion:()=>"1.0.0",beginMutation:async()=> "attempt",invoke:async(command,args)=>{
      if(command==="download_release_asset_resilient")return {path:"/tmp/a.zip",sha256:source.sha256,verified:true};
      if(command==="portable_install"){assert.equal(args.automaticFrom,"1.0.0");assert.equal(args.automaticAttempt,"attempt");return nativeResult;}
      assert.fail(command);
    },openPath:async()=>assert.fail("no interactive fallback")});
    const result=await manager.downloadAndOpen({...managed,assetName:"a.zip"},{automaticFrom:"1.0.0"});
    assert.equal(result.ok,false);assert.equal(result.reconciliationRequired,true);
  }
});


test("manual managed portable operation also requires native read-back",async()=>{
  const managed={...source,portableDirectory:"C:/apps/a",portableExecutable:"a.exe",assetName:"a.exe",assetExtension:".exe"};
  for(const nativeResult of [undefined,{version:"1.0.0",executable:"a.exe"},{version:source.version,executable:null},{version:source.version,executable:"a.exe"}]){
    const manager=createDownloadManager({invoke:async(command,args)=>{
      if(command==="download_release_asset_resilient")return {path:"/tmp/a.exe",sha256:source.sha256,verified:true};
      if(command==="portable_install"){assert.equal(args.assetName,"a.exe");return nativeResult;}
      assert.fail(command);
    },openPath:async()=>assert.fail("no interactive fallback")});
    const result=await manager.downloadAndOpen(managed);
    const ok=nativeResult?.version===source.version&&!!nativeResult?.executable;
    assert.equal(result.ok,ok);
    if(!ok)assert.equal(result.reconciliationRequired,true);
  }
});

test("download-only portable fallback never launches or installs the downloaded package",async()=>{
 const commands=[];
 const manager=createDownloadManager({invoke:async(command)=>{commands.push(command);if(command==="download_release_asset_resilient")return {path:"/tmp/app.zip",sha256:source.sha256,verified:true};assert.fail(command);},openPath:async()=>assert.fail("download-only must never open the package")});
 const result=await manager.downloadAndOpen({...source,portableDirectory:"C:/Apps/Test",assetName:"app.zip"},{downloadOnly:true});
 assert.equal(result.ok,true);assert.deepEqual(commands,["download_release_asset_resilient"]);
 assert.equal(result.source.downloadPath,"/tmp/app.zip");
});

test("unavailable process evidence requires an explicit manual-close confirmation and never schedules a restart",async()=>{
 for(const accept of [false,true]){
  const events=[];
  const manager=createDownloadManager({invoke:async(command)=>{events.push(command);if(command==="download_release_asset_resilient")return {path:"/tmp/app.msi",sha256:source.sha256,verified:true};if(command==="get_running_app_state")throw Error("Native path ambiguous");assert.fail(command);},verifyArtifact:async()=>events.push("verified"),confirmManualClose:async(s,reason)=>{assert.equal(s.id,source.id);assert.match(reason,/Native path ambiguous/);events.push("manual review");return accept;},saveResumeSession:()=>assert.fail("manual close cannot authorize relaunch"),openPath:async()=>events.push("opened")});
  const result=await manager.downloadAndOpen({...source,appIdentifier:"example.app"});
  assert.equal(result.ok,accept);assert.deepEqual(events,["download_release_asset_resilient","verified","get_running_app_state","manual review",...(accept?["opened"]:[])]);
 }
});

test("failed durable restart revocation blocks download and allows retry",async()=>{
 let fail=true;const commands=[];
 const manager=createDownloadManager({deleteResumeSession:async()=>{if(fail)throw Error("settings unavailable");},invoke:async(command)=>{commands.push(command);return {path:"/tmp/app.msi",sha256:source.sha256,verified:true};},openPath:async()=>{}});
 assert.equal((await manager.downloadAndOpen(source)).ok,false);
 assert.equal(manager.getState(source.id).status,"error");
 assert.deepEqual(commands,[]);
 fail=false;assert.equal((await manager.downloadAndOpen(source)).ok,true);
});
test("mutation guards reject a changed route after artifact verification",async()=>{
 let checks=0;const commands=[];
 const manager=createDownloadManager({validateBeforeMutation:async()=>{if(++checks===2)throw Error("route changed");},invoke:async(command)=>{commands.push(command);return {path:"/tmp/app.msi",sha256:source.sha256,verified:true};},openPath:async()=>assert.fail("no stale installer")});
 assert.equal((await manager.downloadAndOpen({...source,appIdentifier:"app"})).ok,false);
 assert.deepEqual(commands,["download_release_asset_resilient"]);
});
test("a failed launch revokes only the new restart consent",async()=>{
 let revocations=0,saves=0;
 const manager=createDownloadManager({deleteResumeSession:async()=>{revocations++;},saveResumeSession:async()=>{saves++;},invoke:async(command)=>{if(command==="download_release_asset_resilient")return {path:"/tmp/app.msi",sha256:source.sha256,verified:true};if(command==="get_running_app_state")return {running:true,isSelf:false};if(command==="quit_running_app")return true;assert.fail(command);},openPath:async()=>{throw Error("launch failed");}});
 assert.equal((await manager.downloadAndOpen({...source,appIdentifier:"app"})).ok,false);
 assert.equal(saves,1);assert.equal(revocations,2);
 assert.equal((await manager.downloadAndOpen({...source,updateAuthority:"vendor"})).ok,false);
 assert.equal(revocations,2);
});
test("manual confirmation failure is not retried as a second confirmation",async()=>{
 let reviews=0;
 const manager=createDownloadManager({invoke:async(command)=>{if(command==="download_release_asset_resilient")return {path:"/tmp/app.msi",sha256:source.sha256,verified:true};if(command==="get_running_app_state")return {running:true,isSelf:false};if(command==="quit_running_app")return false;assert.fail(command);},confirmManualClose:async()=>{reviews++;throw Error("dialog unavailable");},openPath:async()=>assert.fail("no launch")});
 assert.equal((await manager.downloadAndOpen({...source,appIdentifier:"app"})).ok,false);
 assert.equal(reviews,1);
});

test("a failed managed transaction response is uncertain until re-observed",async()=>{
 const source={id:"app",repo:"a/b",url:"https://github.com/a/b",version:"2",assetUrl:"https://example.com/app.zip",assetName:"app.zip",portableDirectory:"C:/App",sha256:"a".repeat(64),releaseCheckSucceeded:true};
 const manager=createDownloadManager({invoke:async command=>{
   if(command==="download_release_asset_resilient")return {path:"/tmp/app.zip",sha256:source.sha256,verified:true};
   if(command==="portable_install")throw Error("Worker connection lost");
   assert.fail(command);
 },openPath:async()=>assert.fail()});
 const result=await manager.downloadAndOpen(source);
 assert.equal(result.ok,false);assert.equal(result.reconciliationRequired,true);
});

test("historical and automatic transfers carry distinct native review context",async()=>{
 const calls=[];
 const make=()=>createDownloadManager({beginMutation:async()=> "attempt",invoke:async(command,args)=>{
   calls.push([command,args]);
   if(command==="download_release_asset_resilient")return {path:"/tmp/app.zip",sha256:source.sha256,verified:true};
   if(command==="portable_install")return {version:"1.2.3",executable:"app.exe"};
   assert.fail(command);
 },openPath:async()=>{}});
 const item={...source,portableDirectory:"C:/App",assetName:"app.zip",downloadPath:"/tmp/previous.zip"};
 assert.equal((await make().downloadAndOpen(item,{historical:true})).ok,true);
 assert.equal(calls[0][1].historical,true);assert.equal(calls[0][1].reviewedVersion,item.version);assert.equal(calls[0][1].previousPath,null);
 calls.length=0;
 assert.equal((await make().downloadAndOpen(item,{automaticFrom:"1.2.2"})).ok,true);
 assert.equal(calls[0][1].automaticFrom,"1.2.2");assert.equal(calls[0][1].reviewedVersion,item.version);
});

test("a throwing observation callback cannot reserve an application forever",async()=>{
 let failed=true;
 const manager=createDownloadManager({installedVersion:()=>{if(failed)throw Error("observation failed");return "1";},invoke:async()=>({path:"/tmp/app.msi",sha256:source.sha256,verified:true}),openPath:async()=>{}});
 assert.equal((await manager.downloadAndOpen(source)).ok,false);
 failed=false;assert.equal((await manager.downloadAndOpen(source)).ok,true);
});

test("managed transaction cannot start without the durable attempt journal",async()=>{
 const events=[];
 const item={...source,portableDirectory:"C:/App",assetName:"app.zip"};
 const manager=createDownloadManager({beginMutation:async()=>{events.push("journal");throw Error("disk full");},invoke:async command=>{events.push(command);if(command==="download_release_asset_resilient")return {path:"/tmp/app.zip",sha256:source.sha256,verified:true};assert.fail("no native mutation");},openPath:async()=>assert.fail()});
 assert.equal((await manager.downloadAndOpen(item)).ok,false);
 assert.deepEqual(events,["download_release_asset_resilient","journal"]);
});
test("native uncertainty finalizes the exact durable attempt",async()=>{
 const item={...source,portableDirectory:"C:/App",assetName:"app.zip"};
 const events=[];
 const manager=createDownloadManager({beginMutation:async()=>{events.push("journal");return "attempt";},onOutcome:async(_source,_kind,_from,result,id)=>{events.push([id,result.reconciliationRequired]);},invoke:async command=>{events.push(command);if(command==="download_release_asset_resilient")return {path:"/tmp/app.zip",sha256:source.sha256,verified:true};throw Error("IPC lost");},openPath:async()=>assert.fail()});
 assert.equal((await manager.downloadAndOpen(item)).reconciliationRequired,true);
 assert.deepEqual(events,["download_release_asset_resilient","journal","portable_install",["attempt",true]]);
});

test("a managed install is not completed until independent readback confirms it",async()=>{
 for(const evidence of [true,false,"unavailable"]){
  const events=[];
  const manager=createDownloadManager({beginMutation:async()=> "attempt",invoke:async command=>{
    if(command==="download_release_asset_resilient")return {path:"/tmp/app.zip",sha256:source.sha256,verified:true};
    if(command==="portable_install"){events.push("install");return {version:source.version,executable:"app.exe"};}
    assert.fail(command);
  },openPath:async()=>assert.fail(),verifyManagedOutcome:async item=>{events.push("readback");assert.equal(item.version,source.version);if(evidence==="unavailable")throw Error("Readback unavailable");return evidence;},onOutcome:async(_s,_k,_f,result)=>events.push(result.ok?"completed":"uncertain")});
  const result=await manager.downloadAndOpen({...source,portableDirectory:"C:/App",assetName:"app.zip"});
  assert.equal(result.ok,evidence===true);
  if(evidence!==true)assert.equal(result.reconciliationRequired,true);
  assert.deepEqual(events,["install","readback",evidence===true?"completed":"uncertain"]);
 }
});

test("cancellation-shaped and checksum-shaped installer IPC errors remain uncertain",async()=>{
 const cancelled=await createDownloadManager({shouldCancel:()=>true,invoke:async()=>assert.fail(),openPath:async()=>assert.fail()}).downloadAndOpen(source);
 assert.ok(cancelled.error);
 for(const message of [cancelled.error,`failed SHA-256 verification. Expected ${"a".repeat(64)}, got ${"b".repeat(64)}.`]){
  const outcomes=[];
  const manager=createDownloadManager({invoke:async command=>{
    if(command==="download_release_asset_resilient")return {path:"/tmp/app.msi",sha256:source.sha256,verified:true};
    assert.fail(command);
  },openPath:async()=>{throw Error(message);},beginMutation:async()=>"attempt",onOutcome:async(_s,_k,_f,result,id)=>outcomes.push([result.reconciliationRequired,id])});
  const result=await manager.downloadAndOpen(source);
  assert.equal(result.ok,false);assert.equal(result.reconciliationRequired,true);
  assert.equal(result.source.hashVerified,true);
  assert.equal(manager.getState(source.id).status,"error");
  assert.deepEqual(outcomes,[[true,"attempt"]]);
 }
});


test("overlapping controls execute in order and failed pause cannot undo a later intent",async()=>{
 let finish,started,releasePause,enteredPause;
 const ready=new Promise(resolve=>{started=resolve;}),paused=new Promise(resolve=>{enteredPause=resolve;});
 const calls=[];
 const manager=createDownloadManager({invoke:async(command,args)=>{
   calls.push([command,args.downloadId,args.sequence]);
   if(command==="download_release_asset_resilient"){started();return new Promise(resolve=>{finish=resolve;});}
   if(command==="pause_download"){enteredPause();return new Promise((_,reject)=>{releasePause=()=>reject(Error("late pause failure"));});}
   if(command==="cancel_download")return true;
   if(command==="download_control_state")return "running";
   assert.fail(command);
 },openPath:async()=>assert.fail("cancelled operation opened installer")});
 const work=manager.downloadAndOpen(source);
 await ready;
 const pause=manager.pause(source.id);
 await paused;
 const cancel=manager.cancel(source.id);
 releasePause();
 await Promise.all([pause,cancel]);
 assert.equal(manager.getState(source.id).status,"cancelling");
 assert.deepEqual(calls.map(row=>row[0]),["download_release_asset_resilient","pause_download","download_control_state","cancel_download"]);assert.ok(calls.every(row=>row[1]===calls[0][1]));assert.notEqual(calls[0][1],source.id);
 assert.deepEqual(calls.map(row=>row[2]),[undefined,1,1,2]);
 finish({path:"/tmp/app.msi",sha256:source.sha256,verified:true});
 assert.equal((await work).ok,false);
 assert.equal(manager.nativeProgressSource(calls[0][1]),undefined);
});
test("control retries missing native registration and never targets a later transfer",async()=>{
 let finish,started;let ready=new Promise(resolve=>{started=resolve;});let nativeId;let count=0;
 const manager=createDownloadManager({invoke:async(command,args)=>{
   if(command==="download_release_asset_resilient"){nativeId=args.downloadId;started();return new Promise(resolve=>{finish=resolve;});}
   if(command==="cancel_download"){assert.equal(args.downloadId,nativeId);return ++count>1;}
   assert.fail(command);
 },openPath:async()=>assert.fail("cancelled operation opened installer")});
 const first=manager.downloadAndOpen(source);await ready;const old=nativeId;
 assert.equal(manager.nativeProgressSource(old),source.id);
 await manager.cancel(source.id);assert.equal(count,2);finish({path:"/tmp/app.msi",sha256:source.sha256,verified:true});assert.equal((await first).ok,false);
 ready=new Promise(resolve=>{started=resolve;});const second=manager.downloadAndOpen(source);await ready;
 assert.notEqual(nativeId,old);assert.equal(manager.nativeProgressSource(old),undefined);
 await manager.cancel(source.id);finish({path:"/tmp/app.msi",sha256:source.sha256,verified:true});assert.equal((await second).ok,false);
});
test("duplicate rejected submission cannot cancel the actual queued owner",async()=>{
 let finish,started;const ready=new Promise(resolve=>{started=resolve;});
 const activeManager=createDownloadManager({invoke:async()=>{started();return new Promise(resolve=>{finish=resolve;});},openPath:async()=>{}});
 const make=()=>createDownloadManager({invoke:async()=>({path:"/tmp/app.msi",sha256:source.sha256,verified:true}),openPath:async()=>{}});
 const active=activeManager.downloadAndOpen(source);await ready;
 const target={...source,id:"queued-owner"};
 const real=make().downloadAndOpen(target);
 const duplicate=make();const rejected=duplicate.downloadAndOpen(target);
 try{
   await duplicate.cancel(target.id);assert.equal((await rejected).ok,false);
 }finally{
   finish({path:"/tmp/app.msi",sha256:source.sha256,verified:true});
   await Promise.allSettled([active,real,rejected]);
 }
 assert.equal((await active).ok,true);assert.equal((await real).ok,true);
});

test("progress observer failure does not abort the transfer or strand a source as busy",async()=>{
 let fail=true,opened=0;
 const manager=createDownloadManager({onProgress:()=>{if(fail)throw Error("observer failure");},invoke:async()=>({path:"/tmp/app.msi",sha256:source.sha256,verified:true}),openPath:async()=>{opened++;}});
 assert.equal((await manager.downloadAndOpen(source)).ok,true);
 assert.equal(manager.getState(source.id).status,"completed");
 assert.equal(opened,1);
 fail=false;assert.equal((await manager.downloadAndOpen(source)).ok,true);
 assert.equal(opened,2);
});

test("status dependency receives real phases and native progress belongs to the exact attempt",async()=>{
 let nativeId,finish,started;const ready=new Promise(resolve=>{started=resolve;});
 const states=[];
 const manager=createDownloadManager({onStatusChange:(id,status)=>states.push([id,status]),invoke:async(command,args)=>{
   if(command==="download_release_asset_resilient"){nativeId=args.downloadId;started();return new Promise(resolve=>{finish=resolve;});}
   assert.fail(command);
 },openPath:async()=>{}});
 const work=manager.downloadAndOpen(source);await ready;
 assert.equal(manager.acceptNativeProgress({downloadId:"old",phase:"downloading",received:5,total:10}),undefined);
 assert.equal(manager.acceptNativeProgress({downloadId:nativeId,phase:"downloading",received:10,total:5}),undefined);
 assert.equal(manager.acceptNativeProgress({downloadId:nativeId,phase:"downloading",received:10,total:null}),source.id);
 finish({path:"/tmp/app.msi",sha256:source.sha256,verified:true});
 assert.equal((await work).ok,true);
 assert.equal(manager.getState(source.id).received,10);
 assert.deepEqual(states.map(row=>row[1]),["downloading","installing","completed"]);
 assert.equal(manager.acceptNativeProgress({downloadId:nativeId,phase:"downloading",received:2,total:null}),undefined);
});

test("lost cancel acknowledgement never silently opens the installer after native completion",async()=>{
 let finish,started;const ready=new Promise(resolve=>{started=resolve;});
 const manager=createDownloadManager({invoke:async(command)=>{
  if(command==="download_release_asset_resilient"){started();return new Promise(resolve=>{finish=resolve;});}
  throw Error("IPC unavailable");
 },openPath:async()=>assert.fail("uncertain cancellation entered installer")});
 const work=manager.downloadAndOpen(source);await ready;
 await manager.cancel(source.id);
 assert.equal(manager.getState(source.id).status,"control-unknown");
 finish({path:"/tmp/app.msi",sha256:source.sha256,verified:true});
 assert.equal((await work).ok,false);
 assert.equal(manager.getState(source.id).status,"idle");
});

test("cancel or transport failure before new evidence preserves a previously downloaded asset",async()=>{
 const existing={...source,downloadPath:"/cache/existing.msi",downloadedSha256:source.sha256,hashVerified:true,verificationStatus:"verified",signatureStatus:"valid",signatureIdentity:"publisher"};
 for(const cancel of [true,false]){
  const manager=createDownloadManager({shouldCancel:()=>cancel,invoke:async()=>{throw Error("network unavailable");},openPath:async()=>assert.fail()});
  const result=await manager.downloadAndOpen(existing);
  assert.equal(result.ok,false);assert.equal(result.source.downloadPath,existing.downloadPath);
  assert.equal(result.source.downloadedSha256,existing.downloadedSha256);assert.equal(result.source.signatureIdentity,"publisher");
 }
});
test("cancel after invalid native download response cannot publish verified evidence",async()=>{
 let finish,started;const ready=new Promise(resolve=>{started=resolve;});
 const manager=createDownloadManager({invoke:async command=>{
  if(command==="download_release_asset_resilient"){started();return new Promise(resolve=>{finish=resolve;});}
  if(command==="cancel_download")return true;
  assert.fail(command);
 },openPath:async()=>assert.fail()});
 const work=manager.downloadAndOpen(source);await ready;await manager.cancel(source.id);
 finish({path:"/cache/untrusted",sha256:"b".repeat(64),verified:true});
 const result=await work;assert.equal(result.ok,false);assert.equal(result.source.downloadPath,undefined);assert.equal(result.source.hashVerified,false);assert.equal(result.source.verificationStatus,"failed");
});

test("observer failures and edits to read snapshots cannot change the transfer outcome",async()=>{
 let manager;let opened=0;
 manager=createDownloadManager({invoke:async()=>({path:"/tmp/app.msi",sha256:source.sha256,verified:true}),onProgress:()=>{const state=manager.getState(source.id);state.status="cancelling";const all=manager.getAllStates();all.get(source.id).status="error";throw Error("render failed");},onStatusChange:async()=>{throw Error("listener failed");},openPath:async()=>{opened++;}});
 const result=await manager.downloadAndOpen(source);
 assert.equal(result.ok,true);assert.equal(opened,1);assert.equal(manager.getState(source.id).status,"completed");
});

test("automatic native mutation cannot start without a durable claim",async()=>{
 const item={...source,portableDirectory:"C:/App",assetName:"app.zip"};
 const calls=[];
 const manager=createDownloadManager({installedVersion:()=>"1.0.0",invoke:async(command)=>{calls.push(command);if(command==="download_release_asset_resilient")return {path:"/tmp/app.zip",sha256:source.sha256,verified:true};assert.fail("no native mutation");},openPath:async()=>assert.fail()});
 assert.equal((await manager.downloadAndOpen(item,{automaticFrom:"1.0.0"})).ok,false);
 assert.deepEqual(calls,["download_release_asset_resilient"]);
});

 test("malformed process or quit evidence cannot silently authorize installer launch",async()=>{
   for(const state of [null,{}, {running:"false",isSelf:false}, {running:false,isSelf:"false"}, {running:true,isSelf:false,launchPath:42}, {running:true,isSelf:false}]){
     let quit=0,review=0;
     const manager=createDownloadManager({invoke:async command=>{
       if(command==="download_release_asset_resilient")return {path:"/tmp/app.msi",sha256:source.sha256,verified:true};
       if(command==="get_running_app_state")return state;
       if(command==="quit_running_app"){quit++;return "true";}
       assert.fail(command);
     },confirmManualClose:async()=>{review++;return false;},openPath:async()=>assert.fail("no installer"),saveResumeSession:()=>assert.fail("no restart consent")});
     assert.equal((await manager.downloadAndOpen({...source,appIdentifier:"example.app"})).ok,false);
     assert.equal(review,1);assert.equal(quit,state?.running===true&&state?.isSelf===false&&state.launchPath===undefined?1:0);
   }
 });

test("a failing external cancellation predicate fails closed before any transfer",async()=>{
 const manager=createDownloadManager({shouldCancel:()=>{throw Error("unavailable cancellation state");},invoke:async()=>assert.fail("unsafe transfer"),openPath:async()=>assert.fail("unsafe installation")});
 const result=await manager.downloadAndOpen(source);
 assert.equal(result.ok,false);assert.equal(result.source.downloadPath,undefined);
 assert.equal(manager.getState(source.id).status,"idle");
});

test("queued downloads retain their reviewed source ID, URL and operation options",async()=>{
 let finish,started;
 const ready=new Promise(resolve=>{started=resolve;});
 const blocker=createDownloadManager({invoke:async()=>new Promise(resolve=>{finish=resolve;started();}),openPath:async()=>{}});
 const active=blocker.downloadAndOpen(source);await ready;
 const reviewed={...source,id:"snapshot-target"},options={downloadOnly:false};
 const requests=[],opened=[];
 const manager=createDownloadManager({invoke:async(command,args)=>{requests.push([command,args]);return {path:"/tmp/queued.msi",sha256:source.sha256,verified:true};},openPath:async path=>opened.push(path)});
 const queued=manager.downloadAndOpen(reviewed,options);
 reviewed.id="changed-id";reviewed.assetUrl="https://different.invalid/file";options.downloadOnly=true;
 try{
   assert.equal(manager.getState("changed-id").status,"idle");
 }finally{
   finish({path:"/tmp/app.msi",sha256:source.sha256,verified:true});
   await Promise.allSettled([active,queued]);
 }
 const result=await queued;
 assert.equal(result.ok,true);assert.equal(result.source.id,"snapshot-target");
 assert.equal(requests[0][1].sourceId,"snapshot-target");assert.equal(requests[0][1].url,source.assetUrl);
 assert.deepEqual(opened,["/tmp/queued.msi"]);
 assert.equal((await manager.downloadAndOpen({...source,id:"snapshot-target"})).ok,true);
});

test("a failed durable outcome write never reports a successful installation",async()=>{
 const manager=createDownloadManager({invoke:async()=>({path:"/tmp/app.msi",sha256:source.sha256,verified:true}),beginMutation:async()=>"attempt",openPath:async()=>{},onOutcome:async()=>{throw Error("disk full");}});
 const result=await manager.downloadAndOpen(source);
 assert.equal(result.ok,false);assert.equal(result.reconciliationRequired,true);assert.match(result.error,/outcome could not be saved/);assert.equal(manager.getState(source.id).status,"error");
});
