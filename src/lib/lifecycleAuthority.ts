import type {TrackedSource} from "./catalog.ts";

/** Shape validation is shared by presentation and lifecycle permission checks. */
export function validConfiguredRoute(source:{packageIdentity?:unknown;portableDirectory?:unknown;trackingOnly?:unknown}):boolean{
  const native=source.packageIdentity!=null, portable=source.portableDirectory!=null;
  if(source.trackingOnly!=null&&typeof source.trackingOnly!=="boolean")return false;
  if(native&&(typeof source.packageIdentity!=="object"||Array.isArray(source.packageIdentity)))return false;
  if(portable&&(typeof source.portableDirectory!=="string"||!source.portableDirectory.trim()))return false;
  return !(native&&portable)&&!(source.trackingOnly===true&&(native||portable));
}

/** Classification can narrow the existing operation route, never create one. */
export function lifecycleAllowed(source:Pick<TrackedSource,"updateAuthority"|"packageIdentity"|"portableDirectory"|"trackingOnly">):boolean{
  if(!validConfiguredRoute(source))return false;
  const authority=source.updateAuthority;
  const native=source.packageIdentity!=null, portable=source.portableDirectory!=null;
  if(authority==null)return true;
  if(authority==="manager")return native&&!portable&&!source.trackingOnly;
  if(authority==="updainium")return portable&&!native&&!source.trackingOnly;
  return false;
}

/** Explicit opening is not permission to install, update, quit or uninstall. */
export function manualLaunchAllowed(source:Pick<TrackedSource,"updateAuthority"|"packageIdentity"|"portableDirectory"|"trackingOnly"|"appIdentifier">):boolean{
 if(!validConfiguredRoute(source)||source.trackingOnly||source.packageIdentity)return false;
 if(lifecycleAllowed(source))return true;
 return source.updateAuthority==="vendor"&&!source.portableDirectory&&typeof source.appIdentifier==="string"&&!!source.appIdentifier.trim();
}
