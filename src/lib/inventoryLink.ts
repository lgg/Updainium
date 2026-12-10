import type {LocalEntry} from "./localInventory.ts";
import type {TrackedSource} from "./catalog.ts";
import type {ExistingInstallation} from "./installationLink.ts";
export function linkableObservation(row:LocalEntry,platform:string|undefined):boolean{
  return Boolean(row.path&&row.build&&(platform==="windows"&&row.adapter==="windows-registry"||platform==="macos"&&row.adapter==="macos-bundle"));
}
export function eligibleInventoryTarget(row:LocalEntry,source:TrackedSource,platform:string|undefined):boolean{
  if(!linkableObservation(row,platform)||source.portableDirectory||source.packageIdentity)return false;
  return !source.appIdentifier||(platform==="windows"?source.appIdentifier.toLowerCase()===row.nativeId.toLowerCase():source.appIdentifier===row.nativeId);
}
export function verifyObservationPreview(row:LocalEntry,preview:ExistingInstallation,platform:string|undefined):boolean{
  if(!linkableObservation(row,platform)||!preview.identifier||preview.version!==row.build||preview.path!==row.path)return false;
  const sameId=platform==="windows"?preview.identifier.toLowerCase()===row.nativeId.toLowerCase():preview.identifier===row.nativeId;
  // The backend independently verifies the selected native identity and version.
  // Never use a saved observation as a substitute for that live inspection.
  return sameId;
}
export function sameObservationReview(review:LocalEntry,current:LocalEntry|undefined):boolean{
  return Boolean(current&&current.id===review.id&&current.adapter===review.adapter&&current.nativeId===review.nativeId&&current.scope===review.scope&&current.name===review.name&&current.path===review.path&&current.build===review.build&&current.evidence===review.evidence&&current.observedAt===review.observedAt&&current.originOverride===review.originOverride&&current.authorityOverride===review.authorityOverride);
}
export function nativeBindingConflict(sources:readonly TrackedSource[],sourceId:string,identifier:string|null|undefined,platform:string|undefined):boolean{
  if(!identifier)return false;
  const normalize=(value:string)=>platform==="windows"?value.toLowerCase():value;
  return sources.some(item=>item.id!==sourceId&&!!item.appIdentifier&&normalize(item.appIdentifier)===normalize(identifier));
}
export function inventoryReviewUrl(sourceId:string,observationId?:string):string{
  const parameters=new URLSearchParams({reviewApp:sourceId});
  if(observationId)parameters.set("reviewObservation",observationId);
  return "/?"+parameters.toString();
}
