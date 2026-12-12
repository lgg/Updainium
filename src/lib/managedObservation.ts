/** A portable manifest can retain a version even when its executable is missing.
 * Preserve that version for repair, but never treat it as a confirmed healthy installation.
 * Likewise, an executable without an installation version does not prove absence. */
export type ManagedObservation={version:string|null;executable:string|null};
export function managedObservationComplete(state:ManagedObservation|undefined):boolean{
  if(!state)return false;
  return state.version===null?state.executable===null:
    typeof state.version==="string"&&state.version.trim().length>0&&typeof state.executable==="string"&&state.executable.trim().length>0;
}
export function managedReadbackMatches(state:ManagedObservation|undefined,observed:string|null|undefined,target:string|null):boolean{
  return managedObservationComplete(state)&&state?.version===target&&observed===target;
}
