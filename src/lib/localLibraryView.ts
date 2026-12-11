import type {LocalEntry} from "./localInventory.ts";
export type LocalLibraryFilter={search:string;name:string;appId:string;systemCategory:string;trackedOnly:boolean;descending:boolean};
/** Keep device observations out of the tracked update/selection list. */
export function filterLocalLibrary(rows:readonly LocalEntry[],filter:LocalLibraryFilter,groups:(row:LocalEntry)=>readonly string[]):LocalEntry[]{
  if(filter.trackedOnly)return [];
  const matches=(value:string,query:string)=>value.toLowerCase().includes(query.trim().toLowerCase());
  return rows.filter(row=>
    [row.name,row.nativeId].some(value=>matches(value,filter.search))&&
    matches(row.name,filter.name)&&matches(row.nativeId,filter.appId)&&
    (!filter.systemCategory||groups(row).includes(filter.systemCategory))
  ).sort((a,b)=>(a.name.localeCompare(b.name)*(filter.descending?-1:1))||a.id.localeCompare(b.id));
}
