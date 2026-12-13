export type ReleaseNotesTranslationCacheEntry={sourceId:string;version:string;language:string;original:string;translated:string;createdAt:string};
// localStorage uses strings. Bound UTF-16 code units (including JSON escaping),
// not an implementation-specific browser quota or physical disk measurement.
export const MAX_NOTES_CACHE_UNITS=1_000_000;
export const MAX_NOTES_ENTRY_UNITS=450_000;
export const MAX_NOTES_CACHE_ENTRIES=24;
const KEY='updainium.releaseNotes.translation.v3';
const LEGACY='updainium.releaseNotes.translation.v2.';
const identity=(row:Pick<ReleaseNotesTranslationCacheEntry,'sourceId'|'version'|'language'>)=>JSON.stringify([row.sourceId,row.version,row.language]);
function text(value:unknown,max:number,empty=false):value is string{return typeof value==='string'&&(empty||value.length>0)&&value.length<=max;}
function valid(value:unknown):value is ReleaseNotesTranslationCacheEntry{
 if(!value||typeof value!=='object')return false;
 const row=value as Partial<ReleaseNotesTranslationCacheEntry>;
 return text(row.sourceId,200)&&text(row.version,512,true)&&text(row.language,64)&&text(row.original,200_000)&&text(row.translated,400_000)&&text(row.createdAt,64)&&Number.isFinite(Date.parse(row.createdAt))&&JSON.stringify(row).length<=MAX_NOTES_ENTRY_UNITS;
}
function project(row:ReleaseNotesTranslationCacheEntry):ReleaseNotesTranslationCacheEntry{
 return {sourceId:row.sourceId,version:row.version,language:row.language,original:row.original,translated:row.translated,createdAt:row.createdAt};
}
export function parseNotesCache(raw:string|null):ReleaseNotesTranslationCacheEntry[]{
 if(!raw||raw.length>MAX_NOTES_CACHE_UNITS)return [];
 try{
  const value:unknown=JSON.parse(raw);if(!Array.isArray(value)||value.length>MAX_NOTES_CACHE_ENTRIES)return [];
  const seen=new Set<string>(),rows:ReleaseNotesTranslationCacheEntry[]=[];
  for(const row of value){if(!valid(row)||seen.has(identity(row)))return [];seen.add(identity(row));rows.push(project(row));}
  return rows;
 }catch{return [];}
}
export function planNotesCacheWrite(raw:string|null,entry:ReleaseNotesTranslationCacheEntry):string|undefined{
 if(!valid(entry))return;
 const rows=[...parseNotesCache(raw).filter(row=>identity(row)!==identity(entry)),project(entry)].map(row=>JSON.stringify(row));
 let units=2+rows.reduce((sum,row)=>sum+row.length,0)+Math.max(0,rows.length-1);
 while(rows.length>MAX_NOTES_CACHE_ENTRIES||units>MAX_NOTES_CACHE_UNITS){const first=rows.shift();if(!first)return;units-=first.length+(rows.length?1:0);}
 return `[${rows.join(',')}]`;
}
type CacheStorage=Pick<Storage,'length'|'key'|'getItem'|'setItem'|'removeItem'>;
function clearLegacy(storage:CacheStorage):number{
 const keys:string[]=[];for(let i=0;i<storage.length;i++){const key=storage.key(i);if(key?.startsWith(LEGACY))keys.push(key);}
 for(const key of keys)storage.removeItem(key);return keys.length;
}
export function readSavedTranslation(storage:CacheStorage,sourceId:string,version:string,language:string){
 clearLegacy(storage);
 return parseNotesCache(storage.getItem(KEY)).find(row=>identity(row)===identity({sourceId,version,language}));
}
export function saveTranslation(storage:CacheStorage,entry:ReleaseNotesTranslationCacheEntry):boolean{
 const next=planNotesCacheWrite(storage.getItem(KEY),entry);if(next===undefined)return false;
 // A single replacement cannot leave a half-updated index or exceed the budget.
 clearLegacy(storage);storage.setItem(KEY,next);return true;
}
export function clearSavedTranslations(storage:CacheStorage):number{
 const raw=storage.getItem(KEY);const count=parseNotesCache(raw).length;
 storage.removeItem(KEY);return count+clearLegacy(storage);
}
