import {installedPackageVersion,nativeExactQuery,type PackageIdentity,type NativeQueryResult} from "./packageIdentity.ts";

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
    if((version===undefined||result.truncated)&&nativeExactQuery(identity.manager)){
      result=await deps.exact(identity,kind==="updates");
      if(!active())return;
      version=installedPackageVersion(result,identity);
    }
    return {version,complete:!result.truncated&&version!==undefined};
  }catch(error){
    if(active())throw error;
  }
}
