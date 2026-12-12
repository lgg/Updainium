import {validSourceId} from "./sourceId.ts";

export const automationModes=["on-discovery","window","manual"] as const;
export type AutomationMode=typeof automationModes[number];
export type AutomationPolicy={mode:AutomationMode;windowStart:string;windowEnd:string;requireAc:boolean};
export type AutomationOverride=Partial<AutomationPolicy>;
export const defaultAutomationPolicy:AutomationPolicy={mode:"on-discovery",windowStart:"22:00",windowEnd:"06:00",requireAc:false};
const record=(v:unknown):v is Record<string,unknown>=>!!v&&typeof v==="object"&&!Array.isArray(v);
const time=(v:unknown):v is string=>typeof v==="string"&&/^(?:[01][0-9]|2[0-3]):[0-5][0-9]$/.test(v)&&v.length===5;
function parse(raw:unknown):AutomationOverride|undefined{
  if(raw===undefined)return {};
  if(!record(raw))return;
  const out:AutomationOverride={};
  for(const [key,value] of Object.entries(raw)){
    if(key==="mode"&&automationModes.includes(value as AutomationMode))out.mode=value as AutomationMode;
    else if(key==="windowStart"&&time(value))out.windowStart=value;
    else if(key==="windowEnd"&&time(value))out.windowEnd=value;
    else if(key==="requireAc"&&typeof value==="boolean")out.requireAc=value;
    else return;
  }
  return out;
}
export function readAutomationOverride(raw:unknown,id?:string):AutomationOverride|undefined{
  if(id!==undefined&&!validSourceId(id))return;
  if(raw===undefined)return {};
  if(!record(raw))return;
  if(id===undefined)return parse(raw.policy);
  if(raw.appPolicies===undefined)return {};
  if(!record(raw.appPolicies))return;
  return parse(Object.hasOwn(raw.appPolicies,id)?raw.appPolicies[id]:undefined);
}
export function effectiveAutomationPolicy(raw:unknown,id?:string):AutomationPolicy|undefined{
  const global=readAutomationOverride(raw),local=id===undefined?{}:readAutomationOverride(raw,id);
  if(!global||!local)return;
  const base={...defaultAutomationPolicy,...global};
  if(base.mode==="window"&&base.windowStart===base.windowEnd)return;
  const result={...base,...local};
  return result.mode==="window"&&result.windowStart===result.windowEnd?undefined:result;
}
export function automationTimeAllowed(raw:unknown,id:string,now=Date.now()):boolean{
  const policy=effectiveAutomationPolicy(raw,id),date=new Date(now);
  if(!policy||policy.mode==="manual"||!validClock(now)||!Number.isFinite(date.getTime()))return false;
  if(policy.mode==="on-discovery")return true;
  const at=date.getHours()*60+date.getMinutes();
  const minutes=(value:string)=>Number(value.slice(0,2))*60+Number(value.slice(3));
  const start=minutes(policy.windowStart),end=minutes(policy.windowEnd);
  return start<end?at>=start&&at<end:at>=start||at<end;
}
const retryInterval=60*60*1000;
const validClock=(v:unknown):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=0&&v<=8640000000000000;
/** A failed discovery after deferral must also consume the retry interval. */
export function deferredRetryDue(deferredAt:number,lastAttempt:unknown,now=Date.now()):boolean{
  if(!validClock(now)||!validClock(deferredAt)||deferredAt>now)return false;
  if(lastAttempt!==undefined&&(!validClock(lastAttempt)||lastAttempt>now))return false;
  return now-Math.max(deferredAt,typeof lastAttempt==="number"?lastAttempt:deferredAt)>=retryInterval;
}
/** Permit one fresh observation at the beginning of each local window, even
 * if a regular check occurred just before it. Further attempts are hourly.
 * Calendar arithmetic (not subtraction of 24 hours) respects DST changes. */
export function windowRetryDue(raw:unknown,id:string,last:unknown,now=Date.now()):boolean{
  const policy=effectiveAutomationPolicy(raw,id);
  if(policy?.mode!=="window"||!automationTimeAllowed(raw,id,now))return false;
  if(last===undefined)return true;
  if(!validClock(last)||last>now)return false;
  if(now-last>=retryInterval)return true;
  const start=new Date(now),at=start.getHours()*60+start.getMinutes();
  const [hour,minute]=policy.windowStart.split(":").map(Number);
  const beginning=hour*60+minute;
  if(at<beginning)start.setDate(start.getDate()-1);
  start.setHours(hour,minute,0,0);
  // A repeated or skipped wall-clock hour must not create a future boundary.
  return start.getTime()<=now&&last<start.getTime();
}
export function patchAutomationPolicy(raw:unknown,id:string|undefined,patch:AutomationOverride):Record<string,unknown>{
  const checked=parse(patch);
  if(!checked||id!==undefined&&!validSourceId(id))throw Error("Invalid automatic update policy.");
  const old=record(raw)?raw:{};
  const next={...old};
  if(id===undefined)next.policy=checked;
  else{
    const apps=record(old.appPolicies)?{...old.appPolicies}:{};
    delete apps[id];
    if(Object.keys(checked).length)Object.defineProperty(apps,id,{value:checked,enumerable:true,writable:true,configurable:true});
    next.appPolicies=apps;
  }
  if(!effectiveAutomationPolicy(next,id))throw Error("Invalid automatic update policy or empty time window.");
  return next;
}
