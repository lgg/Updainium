// Catalog configuration is not evidence of installed ownership or origin.
export type ConfiguredRoute = {
  packageIdentity?: {manager:string;source:string};
  portableDirectory?: string;
  trackingOnly?: boolean;
  installationOrigin?: Origin;
  updateAuthority?: Authority;
};
export type SystemCategory = {id:string;labelKey:string;manager?:string;count:number;observationCount?:number;distinctObservationCount?:number};
import managerContract from "./nativeManagerContract.json" with {type:"json"};
import {originChoices,authorityChoices,originName,originOf,authorityOf,type LocalEntry,type Origin,type Authority} from "./localInventory.ts";
import {originGroups,originGroupLabel,originInGroup,observationCountKey,reconcileInventory,type Reconciliation} from "./inventoryReconciliation.ts";
import {validConfiguredRoute} from "./lifecycleAuthority.ts";
const MANAGERS = Object.keys(managerContract.managers);
const BASE = [
  ["unclassified","systemCategories.unclassified"],
  ["local-observations","localInventory.title"],
  ["local-review","localInventory.reviewOnly"],
  ["local-stale","localInventory.staleFilter"],
  ["tracking-only","systemCategories.trackingOnly"],
  ["managed-portable","systemCategories.managedPortable"],
  ["package-managers","systemCategories.packageManagers"],
  ["stores","systemCategories.stores"],
] as const;

function routeGroups(source:ConfiguredRoute):string[]{
  // An inconsistent configuration is never treated as proof of a managed route.
  if(!validConfiguredRoute(source))return ["unclassified"];
  const routes=Number(Boolean(source.packageIdentity))+Number(Boolean(source.portableDirectory))+Number(source.trackingOnly===true);
  if(routes!==1)return ["unclassified"];
  if(source.trackingOnly)return ["tracking-only"];
  if(source.portableDirectory)return ["managed-portable"];
  const manager=source.packageIdentity?.manager;
  if(!MANAGERS.some(id=>id===manager))return ["unclassified"];
  return [manager==="msstore"?"stores":"package-managers","manager:"+manager];
}

export function configuredGroups(source:ConfiguredRoute):string[]{
  const groups=routeGroups(source);
  if(source.installationOrigin&&originChoices.includes(source.installationOrigin)){
    groups.push("origin:"+source.installationOrigin);
    for(const group of originGroups)if(originInGroup(source.installationOrigin,group))groups.push("origin-group:"+group);
  }else groups.push("origin:unknown");
  if(source.updateAuthority&&authorityChoices.includes(source.updateAuthority))groups.push("authority:"+source.updateAuthority);
  else groups.push("authority:unknown");
  return groups;
}
/** Observation provenance is not a configured install/update route. */
export function localObservationGroups(row:LocalEntry,review?:Reconciliation):string[]{
  const origin=originOf(row),authority=authorityOf(row);
  return ["local-observations",...(review?.needsReview?["local-review"]:[]),...(review?.stale?["local-stale"]:[]),...(origin==="unknown"?["unclassified"]:[]),"origin:"+origin,
    ...originGroups.filter(group=>originInGroup(origin,group)).map(group=>"origin-group:"+group),"authority:"+authority];
}
export function systemCategories(sources:readonly ConfiguredRoute[],observations:readonly LocalEntry[]=[],reviews:ReadonlyMap<string,Reconciliation>=reconcileInventory(observations,Date.now()).byId):SystemCategory[]{
  const counts=new Map<string,number>();
  for(const source of sources)for(const id of configuredGroups(source))counts.set(id,(counts.get(id)??0)+1);
  const observationCounts=new Map<string,number>(),distinct=new Map<string,Set<string>>();
  for(const row of observations)for(const id of localObservationGroups(row,reviews.get(row.id))){
    observationCounts.set(id,(observationCounts.get(id)??0)+1);
    const keys=distinct.get(id)??new Set<string>();keys.add(observationCountKey(row));distinct.set(id,keys);
  }
  const categories:SystemCategory[]=[
    ...BASE.map(([id,labelKey])=>({id,labelKey,count:counts.get(id)??0})),
    ...MANAGERS.map(manager=>({id:"manager:"+manager,labelKey:"systemCategories.manager",manager,count:counts.get("manager:"+manager)??0})),
    ...originGroups.map(group=>({id:"origin-group:"+group,labelKey:"systemCategories.manager",manager:originGroupLabel(group),count:counts.get("origin-group:"+group)??0})),
    ...originChoices.map(origin=>({id:"origin:"+origin,labelKey:"systemCategories.origin",manager:originName(origin),count:counts.get("origin:"+origin)??0})),
    ...authorityChoices.map(authority=>({id:"authority:"+authority,labelKey:"localInventory.authorities."+authority,count:counts.get("authority:"+authority)??0})),
  ];
  return categories.map(category=>({...category,observationCount:observationCounts.get(category.id)??0,distinctObservationCount:distinct.get(category.id)?.size??0}));
}
export function validSystemCategory(value:unknown):value is string {
  return typeof value==="string"&&(value===""||BASE.some(([id])=>id===value)||MANAGERS.some(manager=>value==="manager:"+manager)||originGroups.some(group=>value==="origin-group:"+group)||originChoices.some(origin=>value==="origin:"+origin)||authorityChoices.some(authority=>value==="authority:"+authority));
}
