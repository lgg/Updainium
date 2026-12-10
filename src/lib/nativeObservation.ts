import {installedPackageVersion,nativeExactQuery,identityFromRow,packageIdentityKey,type PackageIdentity,type NativeQueryResult} from "./packageIdentity.ts";

export type NativeObservation={version:string|null|undefined;complete:boolean};
export type NativeObservationDependencies={
  query:(manager:PackageIdentity["manager"],kind:"installed"|"updates")=>Promise<NativeQueryResult>;
  exact:(identity:PackageIdentity,updates:boolean)=>Promise<NativeQueryResult>;
  active:()=>boolean;
  enabled:()=>boolean;
};

export async function observeNativePackage(identity:PackageIdentity,kind:"installed"|"updates",deps:NativeObservationDependencies):Promise<NativeObservation|undefined>{
  const active=()=>deps.active()&&deps.enabled();
  if(!active())return;
  try{
    let result=await deps.query(identity.manager,kind);
    if(!active())return;
    let version=installedPackageVersion(result,identity);
    const known=()=>version===null||(typeof version==="string"&&version.length>0&&version.trim()===version&&new TextEncoder().encode(version).length<=256&&!/[\x00-\x1f\x7f-\x9f]/.test(version));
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
    return {version:known()?version:undefined,complete:!result.truncated&&known()};
  }catch(error){
    if(active())throw error;
  }
}
