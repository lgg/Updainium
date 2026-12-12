import { candidate, type InventoryCandidate } from "./localInventory.ts";
import { identityFromRow, packageIdentityKey, uniqueInventoryIdentities, type NativeQueryResult } from "./packageIdentity.ts";
import type { TrackedSource } from "./catalog.ts";

/** Exact manager association, not evidence that the manager originally installed the app. */
export function packageObservations(result:NativeQueryResult):InventoryCandidate[]{
  if(result.truncated)return [];
  const versions=new Map<string,string>();
  for(const row of result.packages){
    const identity=identityFromRow(result.manager,row);
    if(identity&&row.version)versions.set(packageIdentityKey(identity),row.version);
  }
  return uniqueInventoryIdentities(result).flatMap(identity=>{
    const key=packageIdentityKey(identity),version=versions.get(key);
    if(!version)return [];
    return [candidate({adapter:"native-package",nativeId:key,scope:identity.scope,name:identity.id,build:version})];
  });
}

/** Only an exact package key identifies an already tracked catalog association. */
export function trackedAssociation(row:InventoryCandidate,sources:readonly TrackedSource[]):{kind:"none"|"exact"|"conflict";sourceId?:string}{
  if(row.adapter!=="native-package")return {kind:"none"};
  const matches=sources.filter(source=>source.packageIdentity&&source.packageIdentity.scope===row.scope&&packageIdentityKey(source.packageIdentity)===row.nativeId);
  return matches.length===1?{kind:"exact",sourceId:matches[0].id}:matches.length>1?{kind:"conflict"}:{kind:"none"};
}
