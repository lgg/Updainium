import test from "node:test";import assert from "node:assert/strict";
import {editJob,claimJob,finishJob,dueJobSlot,nextJobRun,recoverJobClaims,acquireJobExecution,normalizeJobs} from "../src/lib/automationJobs.ts";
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
