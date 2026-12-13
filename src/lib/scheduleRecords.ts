import {validVersionIdentity} from "./versionIdentity.ts";
import {executionBinding} from "./sourceAuthorization.ts";
import {validSourceId} from "./sourceId.ts";
import {nativeRevisionValid} from "./packageIdentity.ts";

/** A native manager can publish new content without changing the displayed version. */
export function notificationOfferIdentity(source:TrackedSource):string|undefined{
  const tag=source.releaseTag===undefined?source.version:source.releaseTag;
  if(!validVersionIdentity(tag))return undefined;
  if(source.nativeTargetRevision===undefined)return tag;
  if(!nativeRevisionValid(source.packageIdentity?.manager??"",source.nativeTargetRevision))return undefined;
  const identity=JSON.stringify([tag,source.nativeTargetRevision]);
  return validVersionIdentity(identity)?identity:undefined;
}
import type {TrackedSource,ExternalStatus} from "./catalog.ts";
/** Old native records contain only a display version. We cannot infer which
 * revision was delivered. Suppress that one ambiguous offer by binding the
 * legacy record to the first freshly observed exact revision, without sending
 * a notification. Subsequent revision changes remain independently eligible. */
export function legacyNotificationMatch(source:TrackedSource,previous:unknown):boolean{
  return source.nativeTargetRevision!==undefined&&notificationOfferIdentity(source)!==undefined&&
    validVersionIdentity(previous)&&previous===(source.releaseTag===undefined?source.version:source.releaseTag);
}

/** Merge observations into the latest catalog transaction. A removed or rebound
 * source must not inherit the previous binding's attempt or notification. */
export function mergeScheduleRecords(
  input:unknown, current:readonly TrackedSource[], key:"attempts"|"notified",
  observations:readonly {source:TrackedSource;value:number|string}[], now=Date.now(),
):Record<string,unknown>{
  const record=(value:unknown):value is Record<string,unknown>=>!!value&&typeof value==="object"&&!Array.isArray(value);
  const checks=record(input)?input:{};
  const previous=record(checks[key])?checks[key]:{};
  const valid=(value:unknown):value is number|string=>key==="attempts"
    ?typeof value==="number"&&Number.isSafeInteger(value)&&value>0&&value<=8640000000000000
    :validVersionIdentity(value);
  const rows=new Map<string,TrackedSource>();
  const ambiguous=new Set<string>();
  for(const row of current){
    if(!validSourceId(row.id)||ambiguous.has(row.id))continue;
    if(rows.has(row.id)){rows.delete(row.id);ambiguous.add(row.id);continue;}
    rows.set(row.id,row);
  }
  const next=new Map<string,number|string>();
  for(const id of rows.keys()){
    const value=Object.hasOwn(previous,id)?previous[id]:undefined;
    if(valid(value))next.set(id,value);
  }
  for(const {source,value} of observations){
    const row=rows.get(source.id);
    if(!row||!valid(value)||executionBinding(row)!==executionBinding(source))continue;
    if(key==="attempts"&&typeof value==="number"&&(!Number.isSafeInteger(now)||now<0||now>8640000000000000||value>now))continue;
    // Permission prompts and settings writes can outlive an offer. Never record
    // notification delivery for a changed release, policy or failed observation.
    if(key==="notified"&&(!sameNotificationOffer(source,row)||value!==notificationOfferIdentity(row)))continue;
    const old=next.get(source.id);
    if(key==="attempts"&&typeof old==="number"&&typeof value==="number"&&old<=now&&old>value)continue;
    next.set(source.id,value);
  }
  return {...checks,[key]:Object.fromEntries(next)};
}

/** A successful status from an earlier check or another source binding is not
 * evidence that this scheduled attempt completed. */
export function freshScheduledObservation(
  target:TrackedSource, observed:TrackedSource|undefined, attemptedAt:number|undefined, now=Date.now(),
):boolean{
  if(!observed||observed.id!==target.id||executionBinding(observed)!==executionBinding(target)||
     !Number.isSafeInteger(now)||now<0||now>8640000000000000||
     attemptedAt===undefined||!Number.isSafeInteger(attemptedAt)||attemptedAt<=0||attemptedAt>now||observed.releaseCheckSucceeded!==true)return false;
  const checked=Date.parse(observed.checkedAt);
  return Number.isFinite(checked)&&checked>=attemptedAt&&checked<=now;
}

/** A release fetch alone does not establish a completed comparison. A manual
 * version is an explicit declaration, not a fresh native observation; only
 * an unchanged declaration may be used for a check-only comparison. */
export function freshScheduledComparison(
  target:TrackedSource,observed:TrackedSource|undefined,attemptedAt:number|undefined,
  installedAt:number|undefined,state:ExternalStatus["updateState"],now=Date.now(),
):boolean{
  if(!observed||!freshScheduledObservation(target,observed,attemptedAt,now)||!["not-installed","up-to-date","update-available"].includes(state))return false;
  if(!observed.portableDirectory&&!observed.packageIdentity&&observed.installedVersionSource==="manual"){
    return target.installedVersionSource==="manual"&&!!observed.lastKnownInstalledVersion?.trim()&&
      observed.lastKnownInstalledVersion===target.lastKnownInstalledVersion&&state!=="not-installed";
  }
  return typeof installedAt==="number"&&Number.isSafeInteger(installedAt)&&installedAt>=attemptedAt!&&installedAt<=now;
}

/** Identity of the actual offer, excluding local cache and transient UI fields. */
export function sameNotificationOffer(source:TrackedSource,row:TrackedSource|undefined):boolean{
  return !!row&&row.id===source.id&&executionBinding(row)===executionBinding(source)&&
    source.releaseCheckSucceeded===true&&row.releaseCheckSucceeded===true&&
    (row.releaseTag||row.version)===(source.releaseTag||source.version)&&row.version===source.version&&
    row.normalizedVersion===source.normalizedVersion&&row.releasePrerelease===source.releasePrerelease&&
    row.nativeTargetRevision===source.nativeTargetRevision&&row.nativeInstalledRevision===source.nativeInstalledRevision&&
    row.assetUrl===source.assetUrl&&row.assetName===source.assetName&&row.sha256===source.sha256&&
    row.pinnedVersion===source.pinnedVersion&&row.skippedVersion===source.skippedVersion&&
    JSON.stringify(row.skippedVersions??[])===JSON.stringify(source.skippedVersions??[])&&
    row.ignoreIndefinitely===source.ignoreIndefinitely&&row.ignoredUntil===source.ignoredUntil;
}

function notificationRecords(input:unknown):Record<string,unknown>{
  return input&&typeof input==="object"&&!Array.isArray(input)?input as Record<string,unknown>:{};
}
/** Device-local uncertain handoff, not proof of OS display. */
export function updateNotificationIntent(input:unknown,id:string):string|undefined{
  const intents=notificationRecords(notificationRecords(input).notificationIntents);
  const value=validSourceId(id)&&Object.hasOwn(intents,id)?intents[id]:undefined;
  return validVersionIdentity(value)?value:undefined;
}
/** Re-evaluate the exact offer and permission inside the settings transaction.
 * An unresolved intent must be reviewed, not replayed. */
export function claimUpdateNotifications(
  input:unknown,current:readonly TrackedSource[],offers:readonly TrackedSource[],
  eligible:(row:TrackedSource)=>boolean,
):{checks:Record<string,unknown>;claimed:TrackedSource[]}{
  const checks=notificationRecords(input),prior=notificationRecords(checks.notified);
  const intents=new Map<string,string>(),claimed:TrackedSource[]=[];
  const notified=new Map<string,string>();
  for(const row of current){
    const value=Object.hasOwn(prior,row.id)?prior[row.id]:undefined;
    if(validSourceId(row.id)&&validVersionIdentity(value))notified.set(row.id,value);
  }
  for(const row of current){
    const value=updateNotificationIntent(checks,row.id);
    if(value!==undefined)intents.set(row.id,value);
  }
  for(const offer of offers){
    const matches=current.filter(row=>row.id===offer.id);
    if(matches.length!==1||!validSourceId(offer.id))continue;
    const row=matches[0],value=notificationOfferIdentity(row);
    if(value===undefined||intents.has(row.id)||notified.get(row.id)===value||
      !sameNotificationOffer(offer,row)||!eligible(row))continue;
    if(legacyNotificationMatch(row,notified.get(row.id))){notified.set(row.id,value);continue;}
    intents.set(row.id,value);claimed.push(row);
  }
  return {checks:{...checks,notified:Object.fromEntries(notified),notificationIntents:Object.fromEntries(intents)},claimed};
}
/** Acknowledge only the exact persisted intent. Records non-replay, not
 * OS display. Rebinding/removal invalidates the device-local intent. */
export function acknowledgeUpdateNotifications(
  input:unknown,current:readonly TrackedSource[],claims:readonly {id:string;identity:string}[],
):Record<string,unknown>{
  const checks=notificationRecords(input),notified=new Map<string,string>(),intents=new Map<string,string>();
  const prior=notificationRecords(checks.notified);
  for(const row of current){
    if(!validSourceId(row.id))continue;
    const old=Object.hasOwn(prior,row.id)?prior[row.id]:undefined;
    if(validVersionIdentity(old))notified.set(row.id,old);
    const intent=updateNotificationIntent(checks,row.id);
    if(intent!==undefined)intents.set(row.id,intent);
  }
  for(const claim of claims){
    if(intents.get(claim.id)!==claim.identity)continue;
    intents.delete(claim.id);notified.set(claim.id,claim.identity);
  }
  return {...checks,notificationIntents:Object.fromEntries(intents),notified:Object.fromEntries(notified)};
}
