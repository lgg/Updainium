import {lifecycleAllowed} from "./trackedAuthority.ts";
import type {TrackedSource} from "./catalog.ts";
import {isIgnored} from "./updateChannels.ts";
import {isReleaseBlocked} from "./versionComparison.ts";
import {automationTimeAllowed} from "./automationPolicy.ts";

// Device-local consent is bound to the reviewed installation and selection policy.
// Never serialize it into portable backups.
const fields=["url","portableDirectory","portableExecutable","privateProvider","assetExtension","assetArchitecture","assetPattern","assetPatternMode","updateChannel","releaseTagPattern","versionExtractionPattern","versionExtractionSource","updateAuthority"] as const;
type Binding=Record<typeof fields[number],string|null>;
type Consent={binding:Binding;allowUnsigned:boolean};
function record(value:unknown):value is Record<string,unknown>{return !!value&&typeof value==="object"&&!Array.isArray(value);}
export function automaticBinding(source:TrackedSource):Binding {
  return Object.fromEntries(fields.map(key=>[key,source[key]??null])) as Binding;
}
export function automaticConsent(raw:unknown,source:TrackedSource):Consent|undefined {
  if(!lifecycleAllowed(source)||!source.portableDirectory||source.trackingOnly||source.packageIdentity||source.appIdentifier||!record(raw)||!record(raw.apps)||!Object.hasOwn(raw.apps,source.id))return;
  const entry=raw.apps[source.id];
  if(!record(entry)||!record(entry.binding)||typeof entry.allowUnsigned!=="boolean")return;
  const binding=automaticBinding(source);
  if(!fields.every(key=>entry.binding && ((entry.binding as Record<string,unknown>)[key]===binding[key]||(key==="updateAuthority"&&!Object.hasOwn(entry.binding as object,key)&&binding[key]===null))))return;
  return {binding,allowUnsigned:entry.allowUnsigned};
}
export function setAutomaticConsent(raw:unknown,source:TrackedSource,enabled:boolean,allowUnsigned=false):Record<string,unknown>{
  const previous=record(raw)?raw:{};
  const apps=record(previous.apps)?{...previous.apps}:{};
  delete apps[source.id];
  if(enabled){
    if(!lifecycleAllowed(source)||!source.portableDirectory||source.trackingOnly||source.packageIdentity||source.appIdentifier)throw Error("Only managed portable applications are eligible.");
    Object.defineProperty(apps,source.id,{value:{binding:automaticBinding(source),allowUnsigned},enumerable:true,writable:true,configurable:true});
  }
  return {...previous,apps};
}
export {sameMajorUpgrade} from "./numericVersion.ts";
import {sameMajorUpgrade} from "./numericVersion.ts";
export function automaticCandidate(raw:unknown,source:TrackedSource,installed:string|null|undefined,os:string|undefined):boolean{
  if(!lifecycleAllowed(source)||!record(raw)||raw.enabled!==true||!automationTimeAllowed(raw,source.id)||!automaticConsent(raw,source)||!source.portableDirectory||source.trackingOnly||source.packageIdentity||source.appIdentifier||source.pinnedVersion||(source.ignoredUntil!==undefined&&!Number.isFinite(Date.parse(source.ignoredUntil)))||isIgnored(source)||isReleaseBlocked(source)||source.releaseCheckSucceeded!==true||source.releasePrerelease||source.versionExtractionPattern||source.verificationStatus==="failed"||source.hashVerified===false||!source.assetUrl||!source.sha256||!/^[a-f0-9]{64}$/i.test(source.sha256)||!sameMajorUpgrade(installed,source.version))return false;
  const formats=os==="windows"?(source.assetExtension===".exe"&&source.portableExecutable?/\.exe$/i:/\.zip$/i):os==="linux"?/\.(zip|appimage|tar\.gz)$/i:os==="macos"?/\.(zip|dmg)$/i:null;
  return !!formats&&formats.test(source.assetName);
}
export function automaticSignatureAllowed(consent:Consent,status:string):boolean{
  return status==="trusted"||consent.allowUnsigned&&(status==="unsigned"||status==="unsupported");
}
