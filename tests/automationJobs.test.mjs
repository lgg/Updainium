import test from "node:test";import assert from "node:assert/strict";
import {editJob,claimJob,finishJob,dueJobSlot,nextJobRun,nextDueJob,recoverJobClaims,acquireJobExecution,normalizeJobs} from "../src/lib/automationJobs.ts";
// Keep the baseline explicit across platforms, including Windows where deleting TZ
// after a timezone change does not reliably restore the original default zone.
process.env.TZ="Etc/UTC";
const monday=new Date(2026,11,7,23,0,0).getTime(),target={id:"app",url:"https://github.com/a/b"};
const settings={enabled:true,weekday:1,hour:23,minute:0,missed:"skip",install:false};
const jobs=()=>editJob([],target,settings,monday-86400000,"job");
test("a recurring slot is persisted before work and cannot be reclaimed",()=>{
  const [job]=jobs();assert.equal(dueJobSlot(job,monday),monday);
  const claim=claimJob(jobs(),"job","run",monday);assert.ok(claim);
  assert.equal(claimJob(claim.jobs,"job","other",monday),undefined);
  const completed=finishJob(claim.jobs,"job","run","completed");assert.equal(dueJobSlot(completed[0],monday+60000),undefined);
  assert.equal(new Date(nextJobRun(completed[0],monday)).getDay(),1);
});
test("missed-run policy, edits and interrupted claims",()=>{
  assert.equal(dueJobSlot(jobs()[0],monday+300000),undefined);
  assert.equal(dueJobSlot({...jobs()[0],missed:"within-day"},monday+3600000),monday);
  const edited=editJob(jobs(),target,settings,monday+1000,"new");assert.equal(edited[0].id,"job");assert.equal(dueJobSlot(edited[0],monday+1000),undefined);
  const claim=claimJob(jobs(),"job","run",monday);const release=acquireJobExecution("run");assert.ok(release);
  assert.equal(recoverJobClaims(claim.jobs)[0].lastRun.outcome,"running");assert.equal(acquireJobExecution("other"),undefined);release();
  const recovered=recoverJobClaims(claim.jobs);assert.equal(recovered[0].lastRun.outcome,"interrupted");assert.equal(dueJobSlot(recovered[0],monday),undefined);
  assert.equal(normalizeJobs([{...jobs()[0],lastSlot:"invalid"}]).length,0);
});

test("a DST gap does not permanently shift the weekly wall-clock time",()=>{
  const previous=process.env.TZ;
  try{
    process.env.TZ="America/New_York";
    const sunday=new Date(2026,2,8,4,0,0).getTime();
    const job={...jobs()[0],weekday:0,hour:2,minute:30};
    const next=new Date(nextJobRun(job,sunday));
    assert.equal(next.getDate(),15);assert.equal(next.getHours(),2);assert.equal(next.getMinutes(),30);
  }finally{if(previous===undefined)delete process.env.TZ;else process.env.TZ=previous;}
});

test("ambiguous schedule identities fail closed even with a malformed journal",()=>{
  const [job]=jobs();
  for(const duplicate of [job,{...job,id:"another"},{...job,sourceId:"another"},{...job,lastSlot:"invalid"}]){
    const raw=[job,duplicate];assert.deepEqual(normalizeJobs(raw),[]);
    assert.equal(claimJob(raw,job.id,"run",monday),undefined);
  }
});

test("corrupt sibling jobs cannot be silently discarded by editing or recovery",()=>{
  const [job]=jobs();const raw=[job,{...job,id:"bad",sourceId:"other",lastRun:null}];
  assert.deepEqual(normalizeJobs(raw),[]);assert.throws(()=>editJob(raw,target,settings,monday,"new"));assert.throws(()=>recoverJobClaims(raw));assert.equal(claimJob(raw,job.id,"run",monday),undefined);
});
test("schedule identifiers follow the shared catalog contract",()=>{
  assert.equal(editJob([],{...target,id:"app.example"},settings,monday,"job")[0].sourceId,"app.example");
  assert.throws(()=>editJob([],{...target,id:"constructor"},settings,monday,"job"));
  assert.throws(()=>editJob([],{...target,url:""},settings,monday,"job"));
  assert.throws(()=>editJob([],target,settings,monday,"job\n"));
});


test("editing or re-enabling a claimed wall-clock slot never authorizes a duplicate",()=>{
  const claim=claimJob(jobs(),"job","run",monday);
  const completed=finishJob(claim.jobs,"job","run","completed");
  for(const change of [{},{install:true},{missed:"within-day"},{enabled:false}]){
    const edited=editJob(completed,target,{...settings,...change},monday,"new");
    const enabled=editJob(edited,target,{...settings,...change,enabled:true},monday,"new");
    assert.equal(enabled[0].lastSlot,monday);
    assert.equal(dueJobSlot(enabled[0],monday),undefined);
  }
  const moved=editJob(completed,target,{...settings,hour:22},monday,"new");
  assert.equal(moved[0].lastSlot,undefined);
  assert.equal(dueJobSlot(moved[0],monday),undefined);
});

test("due selection prioritizes expiring slots and is deterministic",()=>{
  const base=jobs()[0],long={...base,id:"long",sourceId:"long-app",missed:"within-day"};
  const short={...base,id:"short",sourceId:"short-app"};
  const tie={...short,id:"aaa",sourceId:"aaa-app"};
  assert.equal(nextDueJob([long,short],monday)?.id,"short");
  assert.equal(nextDueJob([short,long],monday)?.id,"short");
  assert.equal(nextDueJob([short,tie,long],monday)?.id,"aaa");
  assert.equal(nextDueJob([long,short],monday+300000)?.id,"long");
  assert.equal(nextDueJob([{...short,enabled:false}],monday),undefined);
});

test("a timezone change cannot reclaim the same local calendar slot",()=>{
 const previous=process.env.TZ;
 try{
  process.env.TZ="Europe/Amsterdam";
  const first=new Date(2026,11,7,23,0,0).getTime();
  const raw=editJob([],target,settings,first-86400000,"job");
  const claimed=claimJob(raw,"job","run",first);
  assert.equal(claimed.job.lastSlotDay,"2026-12-07");
  const completed=finishJob(claimed.jobs,"job","run","completed");
  process.env.TZ="America/New_York";
  const later=new Date(2026,11,7,23,0,0).getTime();
  assert.ok(later>first);
  assert.equal(dueJobSlot(completed[0],later),undefined);
  assert.equal(claimJob(completed,"job","again",later),undefined);
  assert.equal(new Date(nextJobRun(completed[0],later-60000)).getDate(),14);
  assert.equal(dueJobSlot(completed[0],new Date(2026,11,14,23,0,0).getTime()),new Date(2026,11,14,23,0,0).getTime());
  assert.equal(normalizeJobs([{...completed[0],lastSlotDay:"2026-02-30"}]).length,0);
  assert.equal(normalizeJobs([{...completed[0],lastSlot:undefined}]).length,0);
  assert.equal(normalizeJobs([{...completed[0],lastSlotDay:"2026-12-08"}]).length,0);
 }finally{if(previous===undefined)delete process.env.TZ;else process.env.TZ=previous;}
});

test("manual claims respect creation time, previous run identity and clock rollback",()=>{
 const raw=jobs();
 assert.equal(claimJob(raw,"job","run",raw[0].createdAt-1,true),undefined);
 const claimed=claimJob(raw,"job","run",monday,true);
 const finished=finishJob(claimed.jobs,"job","run","completed");
 assert.equal(claimJob(finished,"job","run",monday+1000,true),undefined);
 assert.equal(claimJob(finished,"job","other",monday-1,true),undefined);
 assert.ok(claimJob(finished,"job","other",monday+1000,true));
 assert.throws(()=>finishJob(claimed.jobs,"job","other","completed"));
 assert.throws(()=>finishJob(claimed.jobs,"job","run","running"));
 assert.throws(()=>finishJob(finished,"job","run","completed"));
 for(const bad of [NaN,Infinity,-1,1.5,8640000000000000]){
  assert.equal(dueJobSlot(raw[0],bad),undefined);
  assert.equal(nextJobRun(raw[0],bad),undefined);
 }
});
test("stale execution disposers cannot release another lease with the same run ID",()=>{
 assert.equal(acquireJobExecution("bad\n"),undefined);
 const first=acquireJobExecution("run");assert.ok(first);first();
 const second=acquireJobExecution("run");assert.ok(second);
 try{first();assert.equal(acquireJobExecution("other"),undefined);}finally{second();}
 const third=acquireJobExecution("other");assert.ok(third);third();
});
