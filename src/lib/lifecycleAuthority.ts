import type {TrackedSource} from "./catalog.ts";

/** Classification can narrow the existing operation route, never create one. */
export function lifecycleAllowed(source:Pick<TrackedSource,"updateAuthority"|"packageIdentity"|"portableDirectory"|"trackingOnly">):boolean{
  const authority=source.updateAuthority;
  if(authority===undefined)return true;
  if(authority==="manager")return !!source.packageIdentity&&!source.trackingOnly;
  if(authority==="updainium")return !!source.portableDirectory&&!source.packageIdentity&&!source.trackingOnly;
  return false;
}
