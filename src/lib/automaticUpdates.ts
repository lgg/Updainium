import {lifecycleAllowed} from "./lifecycleAuthority.ts";
import type {TrackedSource} from "./catalog.ts";
import {isIgnored} from "./updateChannels.ts";
import {isReleaseBlocked} from "./versionComparison.ts";
import {automationTimeAllowed} from "./automationPolicy.ts";
import {automaticConsent,type Consent} from "./automaticConsent.ts";
export * from "./automaticConsent.ts";
const record=(value:unknown):value is Record<string,unknown>=>!!value&&typeof value==="object"&&!Array.isArray(value);

export {sameMajorUpgrade} from "./numericVersion.ts";
import {sameMajorUpgrade} from "./numericVersion.ts";
export function automaticCandidate(raw:unknown,source:TrackedSource,installed:string|null|undefined,os:string|undefined,now=Date.now()):boolean{
  if(!lifecycleAllowed(source)||!record(raw)||raw.enabled!==true||!automationTimeAllowed(raw,source.id,now)||!automaticConsent(raw,source)||!source.portableDirectory||source.trackingOnly||source.packageIdentity||source.appIdentifier||source.pinnedVersion||(source.ignoredUntil!==undefined&&!Number.isFinite(Date.parse(source.ignoredUntil)))||isIgnored(source,new Date(now))||isReleaseBlocked(source)||source.releaseCheckSucceeded!==true||(source.releasePrerelease!=null&&source.releasePrerelease!==false)||(source.releaseTag!=null&&source.releaseTag!==source.version)||source.versionExtractionPattern||source.verificationStatus==="failed"||source.hashVerified===false||!source.assetUrl||!source.sha256||!/^[a-f0-9]{64}$/i.test(source.sha256)||!sameMajorUpgrade(installed,source.version))return false;
  const formats=os==="windows"?(source.assetExtension===".exe"&&source.portableExecutable?/\.exe$/i:/\.zip$/i):os==="linux"?/\.(zip|appimage|tar\.gz)$/i:os==="macos"?/\.(zip|dmg)$/i:null;
  return !!formats&&formats.test(source.assetName);
}
export function automaticSignatureAllowed(consent:Consent,status:string):boolean{
  return status==="trusted"||consent.allowUnsigned&&(status==="unsigned"||status==="unsupported");
}
