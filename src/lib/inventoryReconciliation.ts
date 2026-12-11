import type {LocalEntry,InventoryCandidate,Origin} from "./localInventory.ts";
import {originOf,authorityOf} from "./localInventory.ts";
import contract from "./inventoryContract.json" with {type:"json"};
const groups=contract.originGroups;
export type OriginGroup=keyof typeof groups;
export const originGroups=Object.keys(groups) as OriginGroup[];
export const originGroupLabel=(group:OriginGroup)=>groups[group].label;
export function originInGroup(origin:Origin,group:OriginGroup):boolean{
  return (groups[group].origins as readonly string[]).includes(origin);
}
export function matchesOriginFilter(origin:Origin,filter:string):boolean{
  if(!filter)return true;
  if(originGroups.some(group=>filter==="group:"+group))return originInGroup(origin,filter.slice(6) as OriginGroup);
  return origin===filter;
}
// Only directory-backed evidence with a common product identity namespace can
// count as the same exact observation group. Names and version alone never match.
const productFamilies=contract.productFamilies as Readonly<Record<string,string>>;
export function observedDirectory(row:InventoryCandidate):string|undefined{
  if(!Object.hasOwn(productFamilies,row.adapter)||!row.path)return;
  // Native backends return validated local paths. Do not resolve aliases or
  // case-fold Unix/Windows paths here: case-sensitive installations exist.
  let path=row.path;
  if(/^[a-zA-Z]:[\\/]/.test(path)){
    path=path.replaceAll("\\","/");
    path=path[0].toUpperCase()+path.slice(1);
    if(path.slice(2).includes(":")||path.split("/").slice(1).some(part=>/[ .]$/.test(part)))return;
  }else if(!path.startsWith("/")||path.startsWith("//"))return;
  if(path.includes("\\")||/[\x00-\x1f\x7f-\x9f]/.test(path)||path.split("/").slice(1).some(part=>part==="."||part===".."))return;
  const normalized=path.replace(/\/+$/,"");
  return normalized&&!/^[A-Z]:$/.test(normalized)&&!normalized.includes("//")?normalized:undefined;
}
export function exactObservationGroup(row:InventoryCandidate):string|undefined{
  const path=observedDirectory(row);
  return path?JSON.stringify([productFamilies[row.adapter],row.nativeId,row.scope,path]):undefined;
}
/** Exact matching is for counts and review only, never automatic ownership. */
export function observationCountKey(row:LocalEntry):string{
  const exact=exactObservationGroup(row);
  return exact===undefined?"row:"+row.id:"exact:"+exact;
}
export function distinctObservationCount(rows:readonly LocalEntry[]):number{
  return new Set(rows.map(observationCountKey)).size;
}
export type Reconciliation={sameInstallation:number;sharedPath:number;conflictingBuild:boolean;stale:boolean;needsReview:boolean};
export const OBSERVATION_REVIEW_AGE_MS=7*24*60*60*1000;
export function reconcileInventory(entries:readonly LocalEntry[],now:number):{byId:Map<string,Reconciliation>;exactGroups:number}{
  const groups=new Map<string,LocalEntry[]>(),paths=new Map<string,LocalEntry[]>();
  let separate=0;
  for(const row of entries){
    const key=exactObservationGroup(row),path=observedDirectory(row);
    if(key===undefined){separate++;continue;}
    const same=groups.get(key)??[];same.push(row);groups.set(key,same);
    const shared=paths.get(path!)??[];shared.push(row);paths.set(path!,shared);
  }
  const byId=new Map<string,Reconciliation>();
  for(const row of entries){
    const key=exactObservationGroup(row),path=observedDirectory(row);
    const same=key===undefined?[]:groups.get(key)??[];
    const shared=path===undefined?[]:paths.get(path)??[];
    const conflictingBuild=new Set(same.flatMap(item=>item.build?[item.build]:[])).size>1;
    const sharedPath=shared.length-same.length;
    const stale=!Number.isSafeInteger(now)||now<row.observedAt||now-row.observedAt>=OBSERVATION_REVIEW_AGE_MS;
    byId.set(row.id,{sameInstallation:Math.max(0,same.length-1),sharedPath,conflictingBuild,stale,needsReview:originOf(row)==="unknown"||authorityOf(row)==="unknown"||same.length>1||sharedPath>0||conflictingBuild||stale});
  }
  return {byId,exactGroups:separate+groups.size};
}
