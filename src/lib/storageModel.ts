export type MeasuredSize={bytes:number;files:number;complete:boolean};
export type StorageApp={sourceId:string;name:string;volume?:string|null;managed?:MeasuredSize|null;rollback?:MeasuredSize|null;nativeMeasured?:MeasuredSize|null;nativeEstimatedBytes?:number|null;integrity?:{checked:number;missing:number;modified:number;complete:boolean}|null;error?:string|null};
export type StorageInventory={apps:StorageApp[];cancelled:boolean;complete:boolean};
export const maxCacheCleanupSelection=256;
export type CacheCandidate={fileName:string;bytes:number;revision:string;interruptedPrefetch?:boolean};
export type CacheUsage={completedBytes:number;referencedBytes:number;resumableBytes:number;interruptedBytes:number;reclaimableBytes:number;metadataBytes:number;unknownBytes:number;knownFiles:number;unknownFiles:number};
export type CachePreview={entries:CacheCandidate[];protectedBytes:number;complete:boolean;usage:CacheUsage};
export function cacheTotalBytes(usage:CacheUsage):number{
 return usage.completedBytes+usage.resumableBytes+usage.interruptedBytes+usage.metadataBytes+usage.unknownBytes;
}
export function cachePage(entries:readonly CacheCandidate[],query:string,page:number,size=100){
 const needle=query.trim().toLocaleLowerCase();
 const filtered=entries.filter(entry=>entry.fileName.toLocaleLowerCase().includes(needle));
 const count=Math.max(1,Math.ceil(filtered.length/size));
 const current=Math.min(count,Math.max(1,Math.trunc(page)||1));
 return {entries:filtered.slice((current-1)*size,current*size),count,current,total:filtered.length};
}
export function reviewedCacheSelection(preview:CachePreview,selected:readonly string[]):CacheCandidate[]{
 if(!preview.complete||selected.length===0||selected.length>maxCacheCleanupSelection||new Set(selected).size!==selected.length)throw Error("Cache selection is invalid or incomplete.");
 const chosen=new Set(selected);
 const matches=preview.entries.filter(entry=>chosen.has(entry.fileName));
 if(matches.length!==selected.length||new Set(matches.map(entry=>entry.fileName)).size!==matches.length)throw Error("Cache selection changed; preview again.");
 return matches.map(entry=>({...entry}));
}
export function storageTotals(apps:StorageApp[]){
 const volumes=new Map<string,{volume:string;managed:number;rollback:number;nativeMeasured:number;nativeEstimated:number;partial:boolean}>();let unknown=0,unassigned=0;
 for(const app of apps){
  const hasSize=!!app.managed||!!app.nativeMeasured||app.nativeEstimatedBytes!=null;
  if(!hasSize){unknown++;continue;}
  if(!app.volume){unassigned++;continue;}
  const value=volumes.get(app.volume)??{volume:app.volume,managed:0,rollback:0,nativeMeasured:0,nativeEstimated:0,partial:false};
  value.managed+=app.managed?.bytes??0;value.rollback+=app.rollback?.bytes??0;
  value.nativeMeasured+=app.nativeMeasured?.bytes??0;value.nativeEstimated+=app.nativeEstimatedBytes??0;
  value.partial||=(!!app.managed&&(!app.managed.complete||!app.rollback?.complete))||(!!app.nativeMeasured&&!app.nativeMeasured.complete)||!!app.error;
  volumes.set(app.volume,value);
 }
 return {volumes:[...volumes.values()].sort((a,b)=>a.volume.localeCompare(b.volume)),unknown,unassigned};
}
export function storageBytes(bytes:number):string{if(!Number.isFinite(bytes)||bytes<0)return "—";const units=["B","KiB","MiB","GiB","TiB"];let value=bytes,index=0;while(value>=1024&&index<units.length-1){value/=1024;index++;}return value.toFixed(index?1:0)+" "+units[index];}
