import {nativeRevisionValid,rpmRepositoryObservation,installedPackageVersion,nativeExactQuery,identityFromRow,packageIdentityKey,type PackageIdentity,type NativeQueryResult} from "./packageIdentity.ts";

import {nativeDisplayVersion} from "./nativeVersionEvidence.ts";

export type NativeObservation={version:string|null|undefined;complete:boolean;revision?:string};
export type NativeObservationDependencies={
  query:(manager:PackageIdentity["manager"],kind:"installed"|"updates")=>Promise<NativeQueryResult>;
  exact:(identity:PackageIdentity,updates:boolean)=>Promise<NativeQueryResult>;
  active:()=>boolean;
  enabled:()=>boolean;
  rpmRepository?:string;
};

export async function observeNativePackage(identity:PackageIdentity,kind:"installed"|"updates",deps:NativeObservationDependencies):Promise<NativeObservation|undefined>{
  const active=()=>deps.active()&&deps.enabled();
  if(!active())return;
  try{
    let result=await deps.query(identity.manager,kind);
    if(!active())return;
    if(deps.rpmRepository!==undefined)result=rpmRepositoryObservation(result,identity,deps.rpmRepository,kind==="updates");
    let version=installedPackageVersion(result,identity);
    const known=()=>version===null||nativeDisplayVersion(version);
    if((!known()||result.truncated)&&nativeExactQuery(identity.manager)){
      const observedMatch=result.packages.some(row=>{const key=identityFromRow(result.manager,row);return key&&packageIdentityKey(key)===packageIdentityKey(identity);});
      result=await deps.exact(identity,kind==="updates");
      if(!active())return;
      version=installedPackageVersion(result,identity);
      // A matching row with no usable version is not proof of absence. A
      // conflicting exact result requires another fresh observation.
      if(observedMatch&&version===null)return {version:undefined,complete:false};
    }
    // A row with an unusable version is not a complete installed/update observation.
    // Preserve valid partial evidence, but do not publish malformed versions or infer absence.
    const match=typeof version==="string"?result.packages.find(row=>{const key=identityFromRow(result.manager,row);return key&&packageIdentityKey(key)===packageIdentityKey(identity);}):undefined;
    const revision=nativeRevisionValid(identity.manager,match?.revision)?match.revision:undefined;
    const needsRevision=version!==null&&["flatpak","snap"].includes(identity.manager);
    return {version:known()?version:undefined,complete:!result.truncated&&known()&&(!needsRevision||!!revision),...(revision?{revision}:{})};
  }catch(error){
    if(active())throw error;
  }
}
