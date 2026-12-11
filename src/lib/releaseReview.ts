import {validSourceId} from "./sourceId.ts";
import {validVersionIdentity,validSkippedVersions,maxSkippedVersions} from "./versionIdentity.ts";

export function validReviewTag(tag:unknown):tag is string{
  return validVersionIdentity(tag)&&tag!=="."&&tag!=="..";
}

export function externalReleaseReview(payload:string|null):{id:string;tag:string}{
  const raw:unknown=JSON.parse(payload??"null");
  if(!raw||typeof raw!=="object"||Array.isArray(raw))throw Error("Invalid release review.");
  const value=raw as Record<string,unknown>;
  if(Object.keys(value).length!==2||!Object.hasOwn(value,"id")||!Object.hasOwn(value,"tag")||!validSourceId(value.id)||!validReviewTag(value.tag))throw Error("Invalid release review.");
  return {id:value.id,tag:value.tag};
}

export type VersionPolicyRequest={id:string;operation:"pin"|"unpin"|"skip"|"unskip";version?:string};
export function externalVersionPolicy(payload:string|null):VersionPolicyRequest{
  const raw:unknown=JSON.parse(payload??"null");
  if(!raw||typeof raw!=="object"||Array.isArray(raw))throw Error("Invalid version policy request.");
  const row=raw as Record<string,unknown>,op=row.operation;
  if(!validSourceId(row.id)||!Object.hasOwn(row,"id")||!Object.hasOwn(row,"operation")||
     !(op==="pin"||op==="unpin"||op==="skip"||op==="unskip"))throw Error("Invalid version policy request.");
  if(op==="unpin"){
    if(Object.keys(row).length!==2)throw Error("Unexpected version policy argument.");
    return {id:row.id,operation:op};
  }
  if(Object.keys(row).length!==3||!Object.hasOwn(row,"version")||!validReviewTag(row.version))throw Error("Invalid version identity.");
  return {id:row.id,operation:op,version:row.version};
}
type PolicyFields={id:string;pinnedVersion?:string;skippedVersion?:string;skippedVersions?:string[]};
export function versionPolicySignature(row:PolicyFields):string{
  return JSON.stringify([row.pinnedVersion??null,row.skippedVersion??null,row.skippedVersions??[]]);
}
export function applyExactVersionPolicy<T extends PolicyFields>(row:T,request:VersionPolicyRequest):T{
  const parsed=externalVersionPolicy(JSON.stringify(request));
  if(row.id!==parsed.id)throw Error("Version policy source changed.");
  if(parsed.operation==="unpin")return {...row,pinnedVersion:undefined};
  const version=parsed.version!;
  if(parsed.operation==="pin")return {...row,pinnedVersion:version};
  if(row.skippedVersions!==undefined&&!validSkippedVersions(row.skippedVersions))throw Error("Invalid saved exact skipped-release policy.");
  if(row.skippedVersion!==undefined&&row.skippedVersion!==""&&!validVersionIdentity(row.skippedVersion))throw Error("Invalid saved legacy skipped-release policy.");
  const existing=row.skippedVersions??[];
  if(parsed.operation==="unskip"){
    const remaining=existing.filter(value=>value!==version);
    return {...row,skippedVersion:row.skippedVersion===version?undefined:row.skippedVersion,skippedVersions:remaining.length?remaining:undefined};
  }
  const next=[...new Set([...existing,version])];
  if(next.length>maxSkippedVersions)throw Error("Skipped-release limit reached; restore a release first.");
  return {...row,skippedVersions:next};
}
