export type MeasuredSize={bytes:number;files:number;complete:boolean};
export type StorageApp={sourceId:string;name:string;volume?:string|null;managed?:MeasuredSize|null;rollback?:MeasuredSize|null;integrity?:{checked:number;missing:number;modified:number;complete:boolean}|null;error?:string|null};
export type StorageInventory={apps:StorageApp[];cancelled:boolean;complete:boolean};
export type CacheCandidate={fileName:string;bytes:number;revision:string};
export type CachePreview={entries:CacheCandidate[];protectedBytes:number;complete:boolean};
export function storageTotals(apps:StorageApp[]){
 const volumes=new Map<string,{volume:string;managed:number;rollback:number;partial:boolean}>();let unknown=0;
 for(const app of apps){
  if(!app.volume||!app.managed){unknown++;continue;}
  const value=volumes.get(app.volume)??{volume:app.volume,managed:0,rollback:0,partial:false};
  value.managed+=app.managed.bytes;value.rollback+=app.rollback?.bytes??0;value.partial||=!app.managed.complete||!app.rollback?.complete||!!app.error;
  volumes.set(app.volume,value);
 }
 return {volumes:[...volumes.values()].sort((a,b)=>a.volume.localeCompare(b.volume)),unknown};
}
export function storageBytes(bytes:number):string{if(!Number.isFinite(bytes)||bytes<0)return "—";const units=["B","KiB","MiB","GiB","TiB"];let value=bytes,index=0;while(value>=1024&&index<units.length-1){value/=1024;index++;}return value.toFixed(index?1:0)+" "+units[index];}
