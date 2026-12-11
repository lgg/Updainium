/** Native catalog snapshots distinguish missing, valid UTF-8 and invalid UTF-8.
 * A failed write is safe to retry only when the exact original bytes are still
 * present. Do not silently adopt a later revision, even if it is valid JSON. */
export type SettingsSnapshot={content:string|null;revision:string;invalidUtf8:boolean};
export type CatalogAccess="unloaded"|"ready"|"invalid"|"blocked";
export function validSettingsSnapshot(value:unknown):value is SettingsSnapshot{
  if(!value||typeof value!=="object"||Array.isArray(value))return false;
  const row=value as Record<string,unknown>;
  if(typeof row.revision!=="string"||typeof row.invalidUtf8!=="boolean")return false;
  if(row.revision==="missing")return row.content===null&&!row.invalidUtf8;
  return /^[a-f0-9]{64}$/.test(row.revision)&&(row.invalidUtf8?row.content===null:typeof row.content==="string");
}
export function accessAfterFailedWrite(previous:CatalogAccess,expected:string|undefined,observed:unknown):CatalogAccess{
  return expected!==undefined&&validSettingsSnapshot(observed)&&observed.revision===expected?previous:"blocked";
}
export function recoveryAllowed(access:CatalogAccess,revision:string|undefined):boolean{
  return access==="invalid"&&revision!==undefined&&(revision==="missing"||/^[a-f0-9]{64}$/.test(revision));
}
