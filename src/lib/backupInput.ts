/** Preserve the original repository spelling only if it can be represented
 * by both the browser URL parser and the native repository admission. */
export function backupRepositoryUrl(value:string):URL{
  if(typeof value!=="string"||value.trim()!==value||/[\x00-\x1f\x7f-\x9f\uFEFF]/.test(value)||new TextEncoder().encode(value).length>4096)throw Error("Invalid portable repository URL.");
  try{encodeURIComponent(value);}catch{throw Error("Invalid portable repository URL.");}
  const parsed=new URL(value);
  if(parsed.protocol!=="https:"||!parsed.hostname||parsed.username||parsed.password||parsed.search||parsed.hash||parsed.pathname.split("/").filter(Boolean).length<2)throw Error("Expected an HTTPS repository URL without credentials, query, or fragment.");
  return parsed;
}

/** A matching merge keeps device-local binding and preferences. The private
 * provenance bit, however, cannot be discarded simply because the URL matches. */
export function mergeBackupProvenance<T extends {privateCatalogOrigin?:unknown}>(local:T,incoming:{privateCatalogOrigin?:unknown}):T{
  return incoming.privateCatalogOrigin===true&&local.privateCatalogOrigin!==true?{...local,privateCatalogOrigin:true}:local;
}
