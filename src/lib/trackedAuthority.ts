import type {TrackedSource} from "./catalog.ts";
import {validAuthority,validOrigin,type Authority,type Origin} from "./localInventory.ts";
export type ClassificationPatch={origin:Origin|"keep"|undefined;authority:Authority|"keep"|undefined};

export {lifecycleAllowed} from "./lifecycleAuthority.ts";

export function classifyTracked(source:TrackedSource,patch:ClassificationPatch):TrackedSource{
  if(patch.origin!==undefined&&patch.origin!=="keep"&&!validOrigin(patch.origin)||patch.authority!==undefined&&patch.authority!=="keep"&&!validAuthority(patch.authority))throw Error("Invalid classification");
  return {...source,installationOrigin:patch.origin==="keep"?source.installationOrigin:patch.origin,
    updateAuthority:patch.authority==="keep"?source.updateAuthority:patch.authority};
}
