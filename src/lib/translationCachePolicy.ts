export const MAX_CACHED_MODEL_BYTES=256*1024*1024;
export const MAX_MODEL_CACHE_BYTES=768*1024*1024;
export const MAX_MODEL_CACHE_ENTRIES=32;
export type ModelCacheEntry={key:string;bytes:number};
function validKey(key:unknown):key is string{return typeof key==='string'&&/^[a-f0-9]{64}$/.test(key);}
function validSize(bytes:unknown):bytes is number{return typeof bytes==='number'&&Number.isSafeInteger(bytes)&&bytes>0&&bytes<=MAX_CACHED_MODEL_BYTES;}
export function readModelCacheIndex(value:unknown):ModelCacheEntry[]|null{
 if(!Array.isArray(value)||value.length>MAX_MODEL_CACHE_ENTRIES)return null;
 const keys=new Set<string>();let total=0;const rows:ModelCacheEntry[]=[];
 for(const row of value){
  if(!row||!validKey(row.key)||!validSize(row.bytes)||keys.has(row.key))return null;
  total+=row.bytes;if(total>MAX_MODEL_CACHE_BYTES)return null;
  keys.add(row.key);rows.push({key:row.key,bytes:row.bytes});
 }
 return rows;
}
/** Oldest successfully written artifacts are evicted first. One transaction
 * must apply both the deletion plan and the new index with the new bytes. */
export function planModelCacheWrite(index:readonly ModelCacheEntry[],key:string,bytes:number){
 if(!validKey(key)||!validSize(bytes)||readModelCacheIndex(index)===null)throw Error('Invalid translation cache entry or index.');
 const rows=index.filter(row=>row.key!==key);let total=rows.reduce((sum,row)=>sum+row.bytes,0);const evict:string[]=[];
 while(rows.length>=MAX_MODEL_CACHE_ENTRIES||total+bytes>MAX_MODEL_CACHE_BYTES){const oldest=rows.shift();if(!oldest)throw Error('Translation cache budget exhausted.');total-=oldest.bytes;evict.push(oldest.key);}
 rows.push({key,bytes});return {rows,evict};
}
