import {installedPackageVersion,nativeExactQuery,nativeVersionValid,type PackageIdentity,type NativeQueryResult} from "./packageIdentity.ts";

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
    const known=()=>version===null||nativeVersionValid(version);
    if((!known()||result.truncated)&&nativeExactQuery(identity.manager)){
      result=await deps.exact(identity,kind==="updates");
      if(!active())return;
      version=installedPackageVersion(result,identity);
    }
    // A row with an unusable version is not a complete installed/update observation.
    // Preserve valid partial evidence, but do not publish malformed versions or infer absence.
    return {version:known()?version:undefined,complete:!result.truncated&&known()};
  }catch(error){
    if(active())throw error;
  }
}
