import {httpsRepositoryUrl} from "./httpsRepositoryUrl.ts";

/** Preserve the original repository spelling only if it can be represented
 * by both the browser URL parser and the native repository admission. */
export function backupRepositoryUrl(value:string):URL{
  const parsed=httpsRepositoryUrl(value);
  if(!parsed)throw Error("Expected an HTTPS repository URL without credentials, query, or fragment.");
  return parsed;
}

/** A matching merge keeps device-local binding and preferences. The private
 * provenance bit, however, cannot be discarded simply because the URL matches. */
export function mergeBackupProvenance<T extends {privateCatalogOrigin?:unknown}>(local:T,incoming:{privateCatalogOrigin?:unknown}):T{
  return incoming.privateCatalogOrigin===true&&local.privateCatalogOrigin!==true?{...local,privateCatalogOrigin:true}:local;
}
