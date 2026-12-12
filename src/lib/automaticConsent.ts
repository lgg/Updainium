import {lifecycleAllowed} from "./lifecycleAuthority.ts";
import type {TrackedSource} from "./catalog.ts";
import {validSourceId} from "./sourceId.ts";
import {sameMajorUpgrade} from "./numericVersion.ts";
import {isReleaseBlocked} from "./versionComparison.ts";
import {automationTimeAllowed} from "./automationPolicy.ts";
import {isIgnored} from "./ignorePolicy.ts";

// Device-local consent is bound to the reviewed installation and selection policy.
// Never serialize it into portable backups.
const fields=["url","portableDirectory","portableExecutable","privateProvider","assetExtension","assetArchitecture","assetPattern","assetPatternMode","updateChannel","releaseTagPattern","versionExtractionPattern","versionExtractionSource","updateAuthority","launchArguments","launchEnvironment"] as const;
type Binding=Record<typeof fields[number],string|null>;
export type Consent={binding:Binding;allowUnsigned:boolean};
function record(value:unknown):value is Record<string,unknown>{return !!value&&typeof value==="object"&&!Array.isArray(value);}
export function automaticBinding(source:TrackedSource):Binding {
  return Object.fromEntries(fields.map(key=>[key,source[key]??null])) as Binding;
}
function matchesBinding(saved:unknown,binding:Binding):boolean{
  return record(saved)&&fields.every(key=>saved[key]===binding[key]||
    ((key==="updateAuthority"||key==="launchArguments"||key==="launchEnvironment")&&!Object.hasOwn(saved,key)&&binding[key]===null));
}
function managedAutomaticRoute(source:TrackedSource):boolean{
  return validSourceId(source.id)&&lifecycleAllowed(source)&&typeof source.url==="string"&&!!source.url.trim()&&typeof source.portableDirectory==="string"&&!!source.portableDirectory.trim()&&
    (source.trackingOnly===undefined||source.trackingOnly===false)&&source.packageIdentity===undefined&&source.appIdentifier===undefined&&source.installerDirectory===undefined&&
    fields.every(key=>source[key]===undefined||typeof source[key]==="string");
}
export function automaticDigest(value:unknown):value is string{
  return typeof value==="string"&&value.length===64&&/^[a-f0-9]{64}$/i.test(value);
}
export function automaticConsent(raw:unknown,source:TrackedSource):Consent|undefined {
  if(!managedAutomaticRoute(source)||!record(raw)||!record(raw.apps)||!Object.hasOwn(raw.apps,source.id))return;
  const entry=raw.apps[source.id];
  if(!record(entry)||Object.hasOwn(entry,"pendingAttempt")||!record(entry.binding)||typeof entry.allowUnsigned!=="boolean")return;
  const binding=automaticBinding(source);
  if(!matchesBinding(entry.binding,binding))return;
  return {binding,allowUnsigned:entry.allowUnsigned};
}
/** Keep an interrupted attempt as a restriction, without retaining any
 * authorization that could become active again after a later edit. */
export function reviewOnlyEntry(raw:unknown,id:string):{pendingAttempt:unknown}|undefined{
  if(!validSourceId(id)||!record(raw)||!record(raw.apps)||!Object.hasOwn(raw.apps,id))return;
  const entry=raw.apps[id];
  if(record(entry)&&Object.hasOwn(entry,"pendingAttempt"))return {pendingAttempt:entry.pendingAttempt};
}
export function automaticReviewToken(raw:unknown,id:string):string|undefined{
  const entry=reviewOnlyEntry(raw,id);
  return entry===undefined?undefined:JSON.stringify([entry.pendingAttempt]);
}
export function setAutomaticConsent(raw:unknown,source:TrackedSource,enabled:boolean,allowUnsigned=false):Record<string,unknown>{
  if(!validSourceId(source.id)||typeof enabled!=="boolean"||typeof allowUnsigned!=="boolean")throw Error("Invalid automatic authorization.");
  const previous=record(raw)?raw:{};
  const apps=record(previous.apps)?{...previous.apps}:{};
  delete apps[source.id];
  const pending=reviewOnlyEntry(raw,source.id);
  if(!enabled&&pending)Object.defineProperty(apps,source.id,{value:pending,enumerable:true,writable:true,configurable:true});
  if(enabled){
    if(!managedAutomaticRoute(source))throw Error("Only unambiguous managed portable applications are eligible.");
    Object.defineProperty(apps,source.id,{value:{binding:automaticBinding(source),allowUnsigned},enumerable:true,writable:true,configurable:true});
  }
  return {...previous,apps};
}
/** A durable claim survives process loss and history retention. Only a
 * verified result or an explicit new user authorization can clear it. */
export function automaticReviewRequired(raw:unknown,id:string):boolean{
  return reviewOnlyEntry(raw,id)!==undefined;
}
export function beginAutomaticAttempt(raw:unknown,source:TrackedSource,id:string,from:string):Record<string,unknown>{
  if(!record(raw)||raw.enabled!==true||!automaticConsent(raw,source)||!validSourceId(id)||!sameMajorUpgrade(from,source.version)||typeof source.assetUrl!=="string"||!source.assetUrl||typeof source.assetName!=="string"||!source.assetName||!automaticDigest(source.sha256)||source.pinnedVersion!==undefined||isReleaseBlocked(source)||isIgnored(source)||!automationTimeAllowed(raw,source.id)||source.releaseCheckSucceeded!==true||source.verificationStatus==="failed"||source.hashVerified===false||source.releasePrerelease!=null&&source.releasePrerelease!==false||source.releaseTag!==undefined&&source.releaseTag!==source.version||source.versionExtractionPattern!==undefined)throw Error("Automatic update requires a current reviewed authorization.");
  const apps=raw.apps as Record<string,Record<string,unknown>>;
  return {...raw,apps:{...apps,[source.id]:{...apps[source.id],pendingAttempt:{id,from,to:source.version,sha256:source.sha256.toLowerCase(),assetUrl:source.assetUrl,assetName:source.assetName}}}};
}
export function finishAutomaticAttempt(raw:unknown,source:TrackedSource,id:string,from:string|null|undefined,completed:boolean):unknown{
  if(completed!==true||!from||!managedAutomaticRoute(source)||!automaticDigest(source.sha256)||!validSourceId(id)||!record(raw)||!record(raw.apps)||!Object.hasOwn(raw.apps,source.id))return raw;
  const entry=raw.apps[source.id];
  if(!record(entry)||!record(entry.pendingAttempt)||Object.keys(entry.pendingAttempt).length!==6||entry.pendingAttempt.id!==id||entry.pendingAttempt.from!==from||entry.pendingAttempt.to!==source.version||entry.pendingAttempt.sha256!==source.sha256?.toLowerCase()||entry.pendingAttempt.assetUrl!==source.assetUrl||entry.pendingAttempt.assetName!==source.assetName||!record(entry.binding))return raw;
  const binding=automaticBinding(source);
  if(!matchesBinding(entry.binding,binding))return raw;
  const next={...entry};delete next.pendingAttempt;
  return {...raw,apps:{...raw.apps,[source.id]:next}};
}
