export type MeasuredSize={bytes:number;files:number;complete:boolean};
export type StorageApp={sourceId:string;name:string;volume?:string|null;managed?:MeasuredSize|null;rollback?:MeasuredSize|null;nativeMeasured?:MeasuredSize|null;nativeEstimatedBytes?:number|null;integrity?:{checked:number;missing:number;modified:number;complete:boolean}|null;error?:string|null};
export type StorageInventory={apps:StorageApp[];cancelled:boolean;complete:boolean};
export const maxCacheCleanupSelection=256;
export type CacheCandidate={fileName:string;bytes:number;revision:string;interruptedPrefetch?:boolean;recoveryKind?:"foregroundPartial"|"orphanPayload"|"orphanMetadata"};
export type CacheUsage={completedBytes:number;referencedBytes:number;resumableBytes:number;interruptedBytes:number;reclaimableBytes:number;metadataBytes:number;unknownBytes:number;knownFiles:number;unknownFiles:number};
export type CachePreview={entries:CacheCandidate[];protectedBytes:number;complete:boolean;usage:CacheUsage};
const validBytes=(value:unknown):value is number=>typeof value==="number"&&Number.isSafeInteger(value)&&value>=0;
export function cacheTotalBytes(usage:CacheUsage):number{
 const parts=[usage.completedBytes,usage.resumableBytes,usage.interruptedBytes,usage.metadataBytes,usage.unknownBytes];
 if(!parts.every(validBytes))return NaN;
 const total=parts.reduce((sum,value)=>sum+value,0);
 return validBytes(total)?total:NaN;
}
export function cachePage(entries:readonly CacheCandidate[],query:string,page:number,size=100){
 const needle=query.trim().toLocaleLowerCase();
 const filtered=entries.filter(entry=>entry.fileName.toLocaleLowerCase().includes(needle));
 const pageSize=Number.isSafeInteger(size)&&size>0?Math.min(size,256):100;
 const count=Math.max(1,Math.ceil(filtered.length/pageSize));
 const current=Math.min(count,Math.max(1,Number.isFinite(page)?Math.trunc(page):1));
 return {entries:filtered.slice((current-1)*pageSize,current*pageSize),count,current,total:filtered.length};
}
export function reviewedCacheSelection(preview:CachePreview,selected:readonly string[]):CacheCandidate[]{
 if(preview.complete!==true||selected.length===0||selected.length>maxCacheCleanupSelection||new Set(selected).size!==selected.length)throw Error("Cache selection is invalid or incomplete.");
 const chosen=new Set(selected);
 const matches=preview.entries.filter(entry=>chosen.has(entry.fileName));
 if(matches.length!==selected.length||new Set(matches.map(entry=>entry.fileName.toLowerCase())).size!==matches.length||
    matches.some(entry=>!validBytes(entry.bytes)||!/^[a-f0-9]{64}$/.test(entry.revision)||!entry.fileName||/[\\/\x00-\x1f\x7f-\x9f]/.test(entry.fileName)||entry.fileName==="."||entry.fileName===".."||entry.interruptedPrefetch!==undefined&&typeof entry.interruptedPrefetch!=="boolean"||entry.recoveryKind!==undefined&&!["foregroundPartial","orphanPayload","orphanMetadata"].includes(entry.recoveryKind)||entry.interruptedPrefetch===true&&entry.recoveryKind!==undefined))throw Error("Cache selection changed; preview again.");
 return matches.map(entry=>({...entry}));
}
export function storageTotals(apps:StorageApp[]){
 const volumes=new Map<string,{volume:string;managed:number;rollback:number;nativeMeasured:number;nativeEstimated:number;partial:boolean}>();let unknown=0,unassigned=0;
 for(const app of apps){
  const parts=[app.managed?.bytes,app.rollback?.bytes,app.nativeMeasured?.bytes,app.nativeEstimatedBytes];
  if(!parts.some(validBytes)){unknown++;continue;}
  if(!app.volume){unassigned++;continue;}
  const value=volumes.get(app.volume)??{volume:app.volume,managed:0,rollback:0,nativeMeasured:0,nativeEstimated:0,partial:false};
  const add=(field:"managed"|"rollback"|"nativeMeasured"|"nativeEstimated",bytes:number|null|undefined)=>{
    if(bytes==null)return;
    if(!validBytes(bytes)||!validBytes(value[field]+bytes)){value.partial=true;return;}
    value[field]+=bytes;
  };
  add("managed",parts[0]);add("rollback",parts[1]);add("nativeMeasured",parts[2]);add("nativeEstimated",parts[3]);
  value.partial||=(!!app.managed&&(!app.managed.complete||!app.rollback?.complete))||(!!app.rollback&&(!app.rollback.complete||!app.managed?.complete))||(!!app.nativeMeasured&&!app.nativeMeasured.complete)||!!app.error;
  volumes.set(app.volume,value);
 }
 return {volumes:[...volumes.values()].sort((a,b)=>a.volume.localeCompare(b.volume)),unknown,unassigned};
}
export function storageBytes(bytes:number):string{if(!Number.isFinite(bytes)||bytes<0)return "—";const units=["B","KiB","MiB","GiB","TiB"];let value=bytes,index=0;while(value>=1024&&index<units.length-1){value/=1024;index++;}return value.toFixed(index?1:0)+" "+units[index];}
