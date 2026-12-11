import {test} from "node:test";
import assert from "node:assert/strict";
import {TransferControls,type TransferStatus,type TransferAction,type NativeTransferState} from "../src/lib/transferControls.ts";
function deferred<T>(){
  let resolve!:(value:T)=>void,reject!:(reason:Error)=>void;
  const promise=new Promise<T>((a,b)=>{resolve=a;reject=b;});
  return {promise,resolve,reject};
}
function fixture(invoke:(action:TransferAction,id:string,sequence:number)=>Promise<boolean>,observe:(id:string,sequence:number)=>Promise<NativeTransferState>=async()=>"running",timeoutMs?:number){
  let status:TransferStatus="downloading",error:string|undefined;
  const controls=new TransferControls({status:()=>status,update:(_id,next,detail)=>{status=next;error=detail;},invoke,observe,timeoutMs,cancelled:()=>status==="cancelling",delay:async()=>{}});
  return {controls,get status(){return status;},get error(){return error;},reset:()=>{status="downloading";error=undefined;}};
}
test("preflight and inactive controls never send native IPC",async()=>{
 const f=fixture(async()=>assert.fail("unexpected native command"));
 await f.controls.request("app","pause");assert.equal(f.status,"downloading");
 const a=f.controls.begin("app","native-a");
 await f.controls.request("app","pause");assert.equal(f.status,"paused");
 await f.controls.request("app","resume");assert.equal(f.status,"downloading");
 await f.controls.request("app","cancel");assert.equal(f.status,"cancelling");
 await f.controls.wait("app");f.controls.finish("app",a);
});

test("failed pause is settled before queued cancel; pending controls gate mutation",async()=>{
 const pause=deferred<boolean>(),entered=deferred<void>(),calls:string[]=[];
 const f=fixture(async(action,id)=>{calls.push(action+":"+id);if(action==="pause"){entered.resolve();return pause.promise;}return true;});
 const a=f.controls.begin("app","native-a");a.transferring=true;
 const first=f.controls.request("app","pause");await entered.promise;
 const cancel=f.controls.request("app","cancel");let ready=false;
 const gate=f.controls.wait("app").then(()=>{ready=true;});
 assert.equal(ready,false);pause.reject(Error("late failure"));await Promise.all([first,cancel,gate]);
 assert.deepEqual(calls,["pause:native-a","cancel:native-a"]);assert.equal(f.status,"cancelling");assert.equal(f.error,undefined);
});
test("missing registration is retried and terminal progress is rejected",async()=>{
 let count=0;const f=fixture(async()=>++count>1);const a=f.controls.begin("app","native-a");a.transferring=true;
 assert.equal(f.controls.sourceFor("native-a"),"app");
 await f.controls.request("app","cancel");assert.equal(count,2);assert.equal(f.status,"cancelling");
 a.transferring=false;assert.equal(f.controls.sourceFor("native-a"),undefined);f.controls.finish("app",a);
});
test("an obsolete acknowledgement cannot roll back a later attempt",async()=>{
 const pause=deferred<boolean>(),entered=deferred<void>();let calls=0;
 const f=fixture(async()=>{calls++;entered.resolve();return pause.promise;});
 const a=f.controls.begin("app","native-a");a.transferring=true;
 const pending=f.controls.request("app","pause");await entered.promise;
 f.controls.finish("app",a);f.reset();
 const b=f.controls.begin("app","native-b");
 await f.controls.request("app","pause");
 pause.reject(Error("obsolete"));await pending;
 assert.equal(f.status,"paused");assert.equal(f.error,undefined);assert.equal(calls,1);
 f.controls.finish("app",a);b.transferring=true;assert.equal(f.controls.sourceFor("native-b"),"app");
});
test("registration retry budget restores reviewed state instead of claiming acceptance",async()=>{
 let count=0;const f=fixture(async()=>{count++;return false;});const a=f.controls.begin("app","native-a");a.transferring=true;
 await f.controls.request("app","pause");assert.equal(count,40);assert.equal(f.status,"downloading");assert.match(f.error??"",/not registered/);
});

test("seal drains queued intent and refuses late cancellation after the irreversible boundary",async()=>{
 const pause=deferred<boolean>(),entered=deferred<void>(),calls:string[]=[];
 const f=fixture(async(action)=>{calls.push(action);if(action==="pause"){entered.resolve();return pause.promise;}return true;});
 const a=f.controls.begin("app","native-a");a.transferring=true;
 const first=f.controls.request("app","pause");await entered.promise;
 const seal=f.controls.seal("app");
 const cancel=f.controls.request("app","cancel");
 pause.resolve(true);
 await Promise.all([first,cancel]);
 assert.equal(await seal,false);
 assert.equal(f.status,"cancelling");
 f.controls.finish("app",a);f.reset();
 f.controls.begin("app","native-b");
 assert.equal(await f.controls.seal("app"),true);
 await f.controls.request("app","cancel");
 assert.equal(f.status,"installing");assert.deepEqual(calls,["pause","cancel"]);
});
test("a sealed old attempt cannot authorize a replacement",async()=>{
 const pause=deferred<boolean>(),entered=deferred<void>();
 const f=fixture(async()=>{entered.resolve();return pause.promise;});
 const a=f.controls.begin("app","native-a");a.transferring=true;
 const pending=f.controls.request("app","pause");await entered.promise;
 const seal=f.controls.seal("app");
 f.controls.finish("app",a);f.reset();f.controls.begin("app","native-b");
 pause.resolve(true);await pending;
 assert.equal(await seal,false);assert.equal(f.status,"downloading");
});

test("lost control acknowledgement reads native state rather than inventing the previous state",async()=>{
 let native:NativeTransferState="running";
 const f=fixture(async(action)=>{native=action==="pause"?"paused":action==="resume"?"running":"cancelled";throw Error("response lost");},async()=>native);
 const a=f.controls.begin("app","native-a");a.transferring=true;
 await f.controls.request("app","pause");assert.equal(f.status,"paused");
 await f.controls.request("app","resume");assert.equal(f.status,"downloading");
 await f.controls.request("app","cancel");assert.equal(f.status,"cancelling");
 assert.equal(await f.controls.seal("app"),false);
});
test("unknown native state never permits sealing and completion honors the last local intent",async()=>{
 const f=fixture(async()=>{throw Error("response lost");},async()=>{throw Error("readback unavailable");});
 const a=f.controls.begin("app","native-a");a.transferring=true;
 await f.controls.request("app","cancel");assert.equal(f.status,"control-unknown");
 assert.match(f.error??"",/response lost/);
 const waiting=f.controls.seal("app");
 f.controls.endTransfer("app",a);
 assert.equal(f.status,"cancelling");
 assert.equal(await waiting,false);
});
test("a replacement control can resolve an uncertain state",async()=>{
 let fail=true;
 const f=fixture(async()=>{if(fail)throw Error("response lost");return true;},async()=>"missing");
 const a=f.controls.begin("app","native-a");a.transferring=true;
 await f.controls.request("app","pause");assert.equal(f.status,"control-unknown");
 fail=false;await f.controls.request("app","resume");assert.equal(f.status,"downloading");
 f.controls.endTransfer("app",a);
 assert.equal(await f.controls.seal("app"),true);
});

test("a hung control response is bounded and subsequent intent receives a newer native sequence",async()=>{
 const late=deferred<boolean>();
 const sent:number[]=[],fenced:number[]=[];
 const f=fixture(async(action,_id,seq)=>{sent.push(seq);return action==="pause"?late.promise:true;},async(_id,seq)=>{fenced.push(seq);return "running";},20);
 const a=f.controls.begin("app","native-a");a.transferring=true;
 await f.controls.request("app","pause");
 assert.equal(f.status,"downloading");assert.match(f.error??"",/timed out/);
 await f.controls.request("app","cancel");
 assert.equal(f.status,"cancelling");
 late.resolve(true);await Promise.resolve();
 assert.equal(f.status,"cancelling");assert.deepEqual(sent,[1,2]);assert.deepEqual(fenced,[1]);
});
test("hung control and readback cannot strand the mutation gate after native completion",async()=>{
 const never=()=>new Promise<never>(()=>{});
 const f=fixture(never,never,15);
 const a=f.controls.begin("app","native-a");a.transferring=true;
 await f.controls.request("app","cancel");assert.equal(f.status,"control-unknown");
 f.controls.endTransfer("app",a);
 assert.equal(await f.controls.seal("app"),false);
});

 test("malformed native acknowledgement cannot authorize an irreversible operation",async()=>{
  const f=fixture(async()=>undefined as unknown as boolean,async()=>"missing");
  const a=f.controls.begin("app","native-a");a.transferring=true;
  await f.controls.request("app","cancel");
  assert.equal(f.status,"control-unknown");assert.match(f.error??"",/Invalid native/);
  f.controls.endTransfer("app",a);
  assert.equal(await f.controls.seal("app"),false);
 });
 test("malformed native acknowledgement can be resolved by exact readback",async()=>{
  const f=fixture(async()=>"true" as unknown as boolean,async()=>"running");
  const a=f.controls.begin("app","native-a");a.transferring=true;
  await f.controls.request("app","pause");assert.equal(f.status,"downloading");assert.match(f.error??"",/Invalid native/);
 });

test("paused reversible phases yield to timers and wake on a real control",async()=>{
 const f=fixture(async()=>true);
 const a=f.controls.begin("app","native-a");
 await f.controls.request("app","pause");
 let sealed=false;
 const pending=f.controls.seal("app").then(value=>{sealed=true;return value;});
 await new Promise<void>(resolve=>setTimeout(resolve,0));
 assert.equal(sealed,false);
 await f.controls.request("app","resume");
 assert.equal(await pending,true);
 assert.equal(f.status,"installing");
 f.controls.finish("app",a);
});

test("finishing an attempt wakes all paused waiters without authorizing its replacement",async()=>{
 const f=fixture(async()=>true);
 const a=f.controls.begin("app","native-a");
 await f.controls.request("app","pause");
 const wait=f.controls.wait("app"),seal=f.controls.seal("app");
 f.controls.finish("app",a);f.reset();
 const b=f.controls.begin("app","native-b");
 await wait;assert.equal(await seal,false);
 assert.equal(f.status,"downloading");
 f.controls.finish("app",b);
});
