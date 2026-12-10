import type {TrackedSource} from "./catalog.ts";
import {validAuthority,validOrigin,type Authority,type Origin} from "./localInventory.ts";
export type ClassificationPatch={origin:Origin|"keep"|undefined;authority:Authority|"keep"|undefined};

/** Classification can narrow the existing operation route, never create one. */
export function lifecycleAllowed(source:Pick<TrackedSource,"updateAuthority"|"packageIdentity"|"portableDirectory"|"trackingOnly">):boolean{
  const authority=source.updateAuthority;
  if(authority===undefined)return true;
  if(authority==="manager")return !!source.packageIdentity&&!source.trackingOnly;
  if(authority==="updainium")return !!source.portableDirectory&&!source.packageIdentity&&!source.trackingOnly;
  return false;
}
export function classifyTracked(source:TrackedSource,patch:ClassificationPatch):TrackedSource{
  if(patch.origin!==undefined&&patch.origin!=="keep"&&!validOrigin(patch.origin)||patch.authority!==undefined&&patch.authority!=="keep"&&!validAuthority(patch.authority))throw Error("Invalid classification");
  return {...source,installationOrigin:patch.origin==="keep"?source.installationOrigin:patch.origin,
    updateAuthority:patch.authority==="keep"?source.updateAuthority:patch.authority};
}
