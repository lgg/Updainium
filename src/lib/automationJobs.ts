import {validSourceId} from "./sourceId.ts";
// Local wall-clock scheduling; a persisted slot is consumed before execution.
// A crash leaves an interrupted claim, never an implicit retry of a mutation.
export const jobOutcomes=["running","completed","partial","review-required","cancelled","interrupted"] as const;
export type JobOutcome=typeof jobOutcomes[number];
export type WeeklyJob={id:string;sourceId:string;url:string;enabled:boolean;weekday:number;hour:number;minute:number;missed:"skip"|"within-day";install:boolean;createdAt:number;lastSlot?:number;lastSlotDay?:string;lastRun?:{id:string;at:number;outcome:JobOutcome}};
type JobDraft=Pick<WeeklyJob,"enabled"|"weekday"|"hour"|"minute"|"missed"|"install">;
const MAX_JOBS=100;
const token=validSourceId;
const urlValid=(v:unknown):v is string=>{
  if(typeof v!=="string"||!v.trim()||v.trim()!==v||new TextEncoder().encode(v).length>2048||/[\x00-\x1f\x7f-\x9f]/.test(v))return false;
  try{encodeURIComponent(v);return true;}catch{return false;}
};
const timestamp=(v:unknown):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>0&&v<=8640000000000000;
const integer=(v:unknown,min:number,max:number):v is number=>typeof v==="number"&&Number.isInteger(v)&&v>=min&&v<=max;
function validDay(value:unknown,weekday:number):value is string{
  if(typeof value!=="string"||!/^\d{4}-\d{2}-\d{2}$/.test(value))return false;
  const day=new Date(value+"T00:00:00Z");
  return Number.isFinite(day.getTime())&&day.toISOString().slice(0,10)===value&&day.getUTCDay()===weekday;
}
function object(v:unknown):v is Record<string,unknown>{return !!v&&typeof v==="object"&&!Array.isArray(v);}
function draft(v:unknown):v is JobDraft & Record<string,unknown>{
  return object(v)&&typeof v.enabled==="boolean"&&integer(v.weekday,0,6)&&integer(v.hour,0,23)&&integer(v.minute,0,59)&&(v.missed==="skip"||v.missed==="within-day")&&typeof v.install==="boolean";
}
function parseJobs(raw:unknown):WeeklyJob[]{
  if(raw==null)return [];
  if(!Array.isArray(raw)||raw.length>MAX_JOBS)throw Error("Invalid weekly jobs.");
  const ids=new Set<string>(),targets=new Set<string>(),jobs:WeeklyJob[]=[];
  for(const entry of raw){
    if(!object(entry)||!draft(entry)||!token(entry.id)||!token(entry.sourceId)||!urlValid(entry.url)||!timestamp(entry.createdAt))throw Error("Invalid weekly job.");
    // Ambiguous persisted identities cannot authorize any scheduled execution.
    if(ids.has(entry.id)||targets.has(entry.sourceId))throw Error("Ambiguous weekly jobs.");
    ids.add(entry.id);targets.add(entry.sourceId);
    const run=entry.lastRun;
    let lastRun:WeeklyJob["lastRun"];
    if(object(run)&&token(run.id)&&timestamp(run.at)&&jobOutcomes.includes(run.outcome as JobOutcome))lastRun={id:run.id,at:run.at,outcome:run.outcome as JobOutcome};
    // Invalid journal metadata must not turn a previously claimed job into an unclaimed one.
    if(entry.lastRun!==undefined&&!lastRun||entry.lastSlot!==undefined&&!timestamp(entry.lastSlot)||entry.lastSlotDay!==undefined&&(!timestamp(entry.lastSlot)||!validDay(entry.lastSlotDay,entry.weekday)))throw Error("Invalid weekly job journal.");
    jobs.push({id:entry.id,sourceId:entry.sourceId,url:entry.url,enabled:entry.enabled,weekday:entry.weekday,hour:entry.hour,minute:entry.minute,missed:entry.missed,install:entry.install,createdAt:entry.createdAt,lastSlot:timestamp(entry.lastSlot)?entry.lastSlot:undefined,lastSlotDay:validDay(entry.lastSlotDay,entry.weekday)?entry.lastSlotDay:undefined,lastRun});
  }
  return jobs;
}
export function normalizeJobs(raw:unknown):WeeklyJob[]{try{return parseJobs(raw);}catch{return [];}}
export function editJob(raw:unknown,source:{id:string;url:string},value:JobDraft,now:number,newId:string):WeeklyJob[]{
  if(!draft(value)||!token(source.id)||!token(newId)||!timestamp(now)||!urlValid(source.url))throw Error("Invalid weekly job.");
  const jobs=parseJobs(raw),old=jobs.find(j=>j.sourceId===source.id);
  if(old?.lastRun?.outcome==="running")throw Error("Job is running.");
  if(!old&&jobs.length>=MAX_JOBS)throw Error("Weekly job limit reached.");
  const same=old?.url===source.url?old:undefined;
  const sameSlot=same&&same.weekday===value.weekday&&same.hour===value.hour&&same.minute===value.minute;
  const job:WeeklyJob={...value,id:same?.id??newId,sourceId:source.id,url:source.url,createdAt:now,lastSlot:sameSlot?same.lastSlot:undefined,lastSlotDay:sameSlot?same.lastSlotDay:undefined,lastRun:same?.lastRun};
  // Editing or re-enabling a schedule starts from now; no retroactive job.
  return parseJobs([...jobs.filter(j=>j.sourceId!==source.id),job]);
}
export function deleteJob(raw:unknown,id:string):WeeklyJob[]{
  const jobs=parseJobs(raw);if(jobs.some(j=>j.id===id&&j.lastRun?.outcome==="running"))throw Error("Job is running.");
  return jobs.filter(j=>j.id!==id);
}
type Slot={at:number;day:string};
function slot(job:WeeklyJob,now:number,next:boolean):Slot|undefined{
  if(!timestamp(now)||!draft(job))return;
  const time=new Date(now);
  if(!Number.isFinite(time.getTime())||time.getFullYear()<1970||time.getFullYear()>9999)return;
  const delta=(time.getDay()-job.weekday+7)%7;
  const at=(offset:number):Slot|undefined=>{
    const calendar=new Date(Date.UTC(time.getFullYear(),time.getMonth(),time.getDate()-delta+offset));
    if(!Number.isFinite(calendar.getTime())||calendar.getUTCFullYear()<1970||calendar.getUTCFullYear()>9999)return;
    const day=calendar.toISOString().slice(0,10);
    const instant=new Date(time.getFullYear(),time.getMonth(),time.getDate()-delta+offset,job.hour,job.minute,0,0).getTime();
    return timestamp(instant)?{day,at:instant}:undefined;
  };
  const current=at(0);
  if(!current)return;
  return next?(current.at<=now?at(7):current):(current.at>now?at(-7):current);
}
function claimed(job:WeeklyJob,candidate:Slot):boolean{
  return job.lastSlot!==undefined&&candidate.at<=job.lastSlot||job.lastSlotDay!==undefined&&candidate.day<=job.lastSlotDay;
}
export function nextJobRun(job:WeeklyJob,now:number):number|undefined{
  if(!job.enabled)return;
  const candidate=slot(job,now,true);
  if(!candidate)return;
  // A timezone change can move this week's already-consumed slot forward.
  // Show the actual next eligible date, not the duplicate.
  if(claimed(job,candidate)){
    const after=new Date(candidate.at);
    after.setDate(after.getDate()+1);after.setHours(0,0,0,0);
    const next=slot(job,after.getTime(),true);
    return next&&!claimed(job,next)?next.at:undefined;
  }
  return candidate.at;
}
const jobGraceMs=(job:WeeklyJob)=>job.missed==="within-day"?24*60*60*1000:5*60*1000;
function dueSlot(job:WeeklyJob,now:number):Slot|undefined{
  if(!job.enabled||job.lastRun?.outcome==="running"||job.lastRun&&now<job.lastRun.at)return;
  const candidate=slot(job,now,false);
  if(!candidate||!validDay(candidate.day,job.weekday)||candidate.at<job.createdAt||claimed(job,candidate))return;
  if(now-candidate.at>=0&&now-candidate.at<jobGraceMs(job))return candidate;
}
export function dueJobSlot(job:WeeklyJob,now:number):number|undefined{return dueSlot(job,now)?.at;}
/** Process the nearest deadline first, with stable tie-breaking. Keep the
 * one-claim-per-tick resource bound without preferring day-long catch-ups. */
export function nextDueJob(jobs:readonly WeeklyJob[],now:number):WeeklyJob|undefined{
  let best:{job:WeeklyJob;slot:number;deadline:number}|undefined;
  for(const job of jobs){
    const slot=dueJobSlot(job,now);
    if(slot===undefined)continue;
    const deadline=slot+jobGraceMs(job);
    if(!best||deadline<best.deadline||deadline===best.deadline&&(slot<best.slot||slot===best.slot&&job.id<best.job.id))best={job,slot,deadline};
  }
  return best?.job;
}
export function claimJob(raw:unknown,id:string,runId:string,now:number,manual=false):{jobs:WeeklyJob[];job:WeeklyJob}|undefined{
  const jobs=normalizeJobs(raw),job=jobs.find(j=>j.id===id);
  if(!job||!job.enabled||!token(runId)||!timestamp(now)||now<job.createdAt||job.lastRun?.outcome==="running"||job.lastRun?.id===runId||job.lastRun&&now<job.lastRun.at)return;
  const due=dueSlot(job,now);
  if(!manual&&due===undefined)return;
  const claimed:WeeklyJob={...job,lastSlot:due?.at??job.lastSlot,lastSlotDay:due?.day??job.lastSlotDay,lastRun:{id:runId,at:now,outcome:"running"}};
  return {jobs:jobs.map(j=>j.id===id?claimed:j),job:claimed};
}
export function finishJob(raw:unknown,id:string,runId:string,outcome:Exclude<JobOutcome,"running">):WeeklyJob[]{
  const jobs=parseJobs(raw);
  if(!token(id)||!token(runId)||!jobOutcomes.includes(outcome)||String(outcome)==="running"||
    !jobs.some(j=>j.id===id&&j.lastRun?.id===runId&&j.lastRun.outcome==="running"))throw Error("Weekly job claim is missing, changed or invalid.");
  return jobs.map(j=>j.id===id&&j.lastRun?.id===runId?{...j,lastRun:{...j.lastRun,outcome}}:j);
}
let active:{runId:string}|undefined;
export function acquireJobExecution(runId:string):(()=>void)|undefined{
  if(active||!token(runId))return;
  const lease={runId};active=lease;
  return ()=>{if(active===lease)active=undefined;};
}
export function recoverJobClaims(raw:unknown):WeeklyJob[]{
  return parseJobs(raw).map(j=>j.lastRun?.outcome==="running"&&j.lastRun.id!==active?.runId?{...j,lastRun:{...j.lastRun,outcome:"interrupted"}}:j);
}
