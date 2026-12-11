import {lifecycleAllowed} from "./trackedAuthority.ts";
import type {TrackedSource} from "./catalog.ts";
import {isIgnored} from "./updateChannels.ts";
import {isReleaseBlocked} from "./versionComparison.ts";
import {automationTimeAllowed} from "./automationPolicy.ts";
import {validSourceId} from "./sourceId.ts";

// Device-local consent is bound to the reviewed installation and selection policy.
// Never serialize it into portable backups.
const fields=["url","portableDirectory","portableExecutable","privateProvider","assetExtension","assetArchitecture","assetPattern","assetPatternMode","updateChannel","releaseTagPattern","versionExtractionPattern","versionExtractionSource","updateAuthority","launchArguments","launchEnvironment"] as const;
type Binding=Record<typeof fields[number],string|null>;
type Consent={binding:Binding;allowUnsigned:boolean};
function record(value:unknown):value is Record<string,unknown>{return !!value&&typeof value==="object"&&!Array.isArray(value);}
export function automaticBinding(source:TrackedSource):Binding {
  return Object.fromEntries(fields.map(key=>[key,source[key]??null])) as Binding;
}
function managedAutomaticRoute(source:TrackedSource):boolean{
  return validSourceId(source.id)&&lifecycleAllowed(source)&&!!source.portableDirectory&&source.trackingOnly!==true&&!source.packageIdentity&&!source.appIdentifier&&!source.installerDirectory;
}
export function automaticConsent(raw:unknown,source:TrackedSource):Consent|undefined {
  if(!managedAutomaticRoute(source)||!record(raw)||!record(raw.apps)||!Object.hasOwn(raw.apps,source.id))return;
  const entry=raw.apps[source.id];
  if(!record(entry)||Object.hasOwn(entry,"pendingAttempt")||!record(entry.binding)||typeof entry.allowUnsigned!=="boolean")return;
  const binding=automaticBinding(source);
  if(!fields.every(key=>entry.binding && ((entry.binding as Record<string,unknown>)[key]===binding[key]||((key==="updateAuthority"||key==="launchArguments"||key==="launchEnvironment")&&!Object.hasOwn(entry.binding as object,key)&&binding[key]===null))))return;
  return {binding,allowUnsigned:entry.allowUnsigned};
}
export function setAutomaticConsent(raw:unknown,source:TrackedSource,enabled:boolean,allowUnsigned=false):Record<string,unknown>{
  if(!validSourceId(source.id))throw Error("Invalid source identity.");
  const previous=record(raw)?raw:{};
  const apps=record(previous.apps)?{...previous.apps}:{};
  delete apps[source.id];
  if(enabled){
    if(!managedAutomaticRoute(source))throw Error("Only unambiguous managed portable applications are eligible.");
    Object.defineProperty(apps,source.id,{value:{binding:automaticBinding(source),allowUnsigned},enumerable:true,writable:true,configurable:true});
  }
  return {...previous,apps};
}
/** A durable claim survives process loss and history retention. Only a
 * verified result or an explicit new user authorization can clear it. */
export function automaticReviewRequired(raw:unknown,id:string):boolean{
  if(!validSourceId(id)||!record(raw)||!record(raw.apps)||!Object.hasOwn(raw.apps,id))return false;
  const entry=raw.apps[id];
  return record(entry)&&Object.hasOwn(entry,"pendingAttempt");
}
export function beginAutomaticAttempt(raw:unknown,source:TrackedSource,id:string,from:string):Record<string,unknown>{
  if(!record(raw)||raw.enabled!==true||!automaticConsent(raw,source)||!validSourceId(id)||!sameMajorUpgrade(from,source.version)||!source.sha256||!/^[a-f0-9]{64}$/i.test(source.sha256))throw Error("Automatic update requires a current reviewed authorization.");
  const apps=raw.apps as Record<string,Record<string,unknown>>;
  return {...raw,apps:{...apps,[source.id]:{...apps[source.id],pendingAttempt:{id,from,to:source.version,sha256:source.sha256.toLowerCase()}}}};
}
export function finishAutomaticAttempt(raw:unknown,source:TrackedSource,id:string,completed:boolean):unknown{
  if(!completed||!record(raw)||!record(raw.apps)||!Object.hasOwn(raw.apps,source.id))return raw;
  const entry=raw.apps[source.id];
  if(!record(entry)||!record(entry.pendingAttempt)||entry.pendingAttempt.id!==id||entry.pendingAttempt.to!==source.version||entry.pendingAttempt.sha256!==source.sha256?.toLowerCase()||!record(entry.binding))return raw;
  const binding=automaticBinding(source);
  if(!fields.every(key=>entry.binding && ((entry.binding as Record<string,unknown>)[key]===binding[key]||((key==="updateAuthority"||key==="launchArguments"||key==="launchEnvironment")&&!Object.hasOwn(entry.binding as object,key)&&binding[key]===null))))return raw;
  const next={...entry};delete next.pendingAttempt;
  return {...raw,apps:{...raw.apps,[source.id]:next}};
}
export {sameMajorUpgrade} from "./numericVersion.ts";
import {sameMajorUpgrade} from "./numericVersion.ts";
export function automaticCandidate(raw:unknown,source:TrackedSource,installed:string|null|undefined,os:string|undefined,now=Date.now()):boolean{
  if(!lifecycleAllowed(source)||!record(raw)||raw.enabled!==true||!automationTimeAllowed(raw,source.id,now)||!automaticConsent(raw,source)||!source.portableDirectory||source.trackingOnly||source.packageIdentity||source.appIdentifier||source.pinnedVersion||(source.ignoredUntil!==undefined&&!Number.isFinite(Date.parse(source.ignoredUntil)))||isIgnored(source)||isReleaseBlocked(source)||source.releaseCheckSucceeded!==true||(source.releasePrerelease!=null&&source.releasePrerelease!==false)||(source.releaseTag!=null&&source.releaseTag!==source.version)||source.versionExtractionPattern||source.verificationStatus==="failed"||source.hashVerified===false||!source.assetUrl||!source.sha256||!/^[a-f0-9]{64}$/i.test(source.sha256)||!sameMajorUpgrade(installed,source.version))return false;
  const formats=os==="windows"?(source.assetExtension===".exe"&&source.portableExecutable?/\.exe$/i:/\.zip$/i):os==="linux"?/\.(zip|appimage|tar\.gz)$/i:os==="macos"?/\.(zip|dmg)$/i:null;
  return !!formats&&formats.test(source.assetName);
}
export function automaticSignatureAllowed(consent:Consent,status:string):boolean{
  return status==="trusted"||consent.allowUnsigned&&(status==="unsigned"||status==="unsupported");
}
