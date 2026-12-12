import {lifecycleAllowed} from "./trackedAuthority.ts";
import type {TrackedSource} from "./catalog.ts";
import {nativeActionSupported,nativeInstallAllowed,nativeMutationReady,nativeUpdateAllowed,nativeReviewedVersionValid,packageIdentityKey,validNativeOptions,type NativeActionKind,type PackageIdentity,type NativeOptions} from "./packageIdentity.ts";

export type NativeObservationState={
  enabled:boolean;
  installed:string|null|undefined;
  installedComplete:boolean;
  updatesComplete:boolean;
};
export type NativeActionReview={
  sourceId:string;
  identity:PackageIdentity;
  kind:NativeActionKind;
  expectedInstalled:string|null;
  target?:string;
  options?:NativeOptions;
  key:string;
};

/** A reviewed operation binds the exact manager identity, observation,
 * local options and version policy. The backend still performs native
 * preflight and reconciliation immediately before and after execution. */
export function reviewNativeAction(source:TrackedSource,state:NativeObservationState,kind:NativeActionKind):NativeActionReview|undefined{
  const identity=source.packageIdentity;
  const installed=state.installed;
  if(!lifecycleAllowed(source)||!identity||source.trackingOnly||source.privateProvider!==undefined||source.appIdentifier!==undefined||source.portableDirectory!==undefined||source.portableExecutable!==undefined||source.installerDirectory!==undefined||source.launchArguments!==undefined||source.launchEnvironment!==undefined||!state.enabled||!nativeActionSupported(identity,kind)||
    !nativeMutationReady(kind,state.installedComplete,state.updatesComplete)||
    installed===undefined||(installed!==null&&!nativeReviewedVersionValid(identity,kind,"installed",installed))||
    (source.nativeOptions!==undefined&&!validNativeOptions(source.nativeOptions,identity)))return;
  if(kind==="install"){
    if(installed!==null||!nativeInstallAllowed(source))return;
  }else if(!installed)return;
  if(kind==="update"&&(!source.releaseCheckSucceeded||!nativeReviewedVersionValid(identity,kind,"target",source.version)||source.version===installed||!nativeUpdateAllowed(identity,source,source.version)))return;
  const target=kind==="update"?source.version:undefined;
  const options=source.nativeOptions?{...source.nativeOptions}:undefined;
  const key=JSON.stringify([source.id,source.url,packageIdentityKey(identity),kind,installed,target,options??null,source.pinnedVersion??null,source.skippedVersion??null,source.skippedVersions??[],source.updateAuthority??null]);
  return {sourceId:source.id,identity:{...identity},kind,expectedInstalled:installed,target,options,key};
}
export function reviewNativeInstallOrUpdate(source:TrackedSource,state:NativeObservationState):NativeActionReview|undefined{
  return reviewNativeAction(source,state,state.installed===null?"install":"update");
}
