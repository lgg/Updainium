/** Persisted cache evidence shared by the catalog and download outcome logic. */
export type CacheFields={
  downloadPath?:string;
  downloadedSha256?:string;
  hashVerified?:boolean;
  verificationStatus?:"verified"|"pending"|"unverified"|"failed"|"unavailable";
  signatureStatus?:"valid"|"invalid"|"unavailable";
  signatureIdentity?:string;
};
/** Legacy catalogs may have either positive field, but contradictory or explicit
 * non-verified evidence must never render as verified or enter a verified-only batch. */
export function hasVerifiedCacheEvidence(source:{verificationStatus?:string;hashVerified?:boolean}|null|undefined):boolean{
  if(!source||source.hashVerified!==undefined&&source.hashVerified!==true)return false;
  return source.verificationStatus===undefined?source.hashVerified===true:source.verificationStatus==="verified";
}
export type DownloadedArtifact={path:string;sha256:string;verified:boolean};
const keys=["downloadPath","downloadedSha256","hashVerified","verificationStatus","signatureStatus","signatureIdentity"] as const;
function sameCache(left:CacheFields,right:CacheFields):boolean{return keys.every(key=>left[key]===right[key]);}
export function cacheFields(source:CacheFields):CacheFields{
  return {downloadPath:source.downloadPath,downloadedSha256:source.downloadedSha256,hashVerified:source.hashVerified,verificationStatus:source.verificationStatus,signatureStatus:source.signatureStatus,signatureIdentity:source.signatureIdentity};
}
/** A retry or late observation cannot erase a newer independently reviewed cache. */
export function mergeDownloadCache<T extends CacheFields>(current:T,reviewed:CacheFields,result:CacheFields):T{
  if(!sameCache(current,reviewed)||sameCache(reviewed,result))return current;
  return {...current,...cacheFields(result)};
}
const digest=(value:unknown):value is string=>typeof value==="string"&&value.length===64&&/^[a-f0-9]{64}$/i.test(value);
export function failedCache(computed?:unknown):CacheFields{
  return {downloadPath:undefined,downloadedSha256:digest(computed)?computed.toLowerCase():undefined,hashVerified:false,verificationStatus:"failed",signatureStatus:"unavailable",signatureIdentity:undefined};
}
/** Metadata refresh does not hash bytes. It can retain existing evidence only
 * for the same asset, never promote failed, pending or unsigned evidence. */
export function refreshedCache(source:CacheFields,sameAsset:boolean,expected:string|undefined):CacheFields{
  if(!sameAsset)return {downloadPath:undefined,downloadedSha256:undefined,hashVerified:undefined,verificationStatus:expected?"pending":"unavailable",signatureStatus:"unavailable",signatureIdentity:undefined};
  const actual=source.downloadedSha256;
  const status=source.verificationStatus;
  if(source.hashVerified!==undefined&&source.hashVerified!==true||
     status!==undefined&&!["verified","pending","unverified","unavailable"].includes(status)||
     actual!==undefined&&(!digest(actual)||!!expected&&actual.toLowerCase()!==expected.toLowerCase())){
    return failedCache(actual);
  }
  const verified=!!expected&&source.hashVerified===true&&(status===undefined||status==="verified")&&digest(actual)&&actual.toLowerCase()===expected.toLowerCase()&&typeof source.downloadPath==="string"&&!!source.downloadPath.trim();
  return {...cacheFields(source),hashVerified:verified?true:undefined,verificationStatus:verified?"verified":expected?"pending":"unavailable",signatureStatus:source.signatureStatus??"unavailable"};
}
export function downloadedCache(source:CacheFields&{sha256?:string},value:unknown):{ok:boolean;fields:CacheFields}{
  const artifact=value&&typeof value==="object"?value as Partial<DownloadedArtifact>:{};
  const expected=typeof source.sha256==="string"?source.sha256.replace(/^sha256:/i,"").toLowerCase():undefined;
  // An explicitly supplied but malformed checksum is not an unsigned release.
  const invalidExpected=source.sha256!==undefined&&!digest(expected);
  if(invalidExpected||typeof artifact.path!=="string"||!artifact.path.trim()||artifact.path.length>4096||/[\u0000-\u001f]/.test(artifact.path)||
     !digest(artifact.sha256)||typeof artifact.verified!=="boolean"||
     expected&&(!artifact.verified||artifact.sha256.toLowerCase()!==expected)){
    return {ok:false,fields:failedCache(artifact.sha256)};
  }
  const normalized=artifact.sha256.toLowerCase();
  const same=source.downloadPath===artifact.path&&source.downloadedSha256?.toLowerCase()===normalized;
  return {ok:true,fields:{downloadPath:artifact.path,downloadedSha256:normalized,hashVerified:expected?true:undefined,verificationStatus:expected?"verified":"unavailable",signatureStatus:same?source.signatureStatus:"unavailable",signatureIdentity:same?source.signatureIdentity:undefined}};
}

/** A local hash is evidence about the reviewed cache, not a new download.
 * Unsigned cached bytes must have a matching prior download digest; unrecorded
 * or changed bytes must be downloaded again. */
export function recheckedCache(source:CacheFields&{sha256?:string},computed:unknown):{ok:boolean;fields:CacheFields}{
  if(!digest(computed)||source.downloadedSha256===undefined&&source.sha256===undefined||source.downloadedSha256!==undefined&&
     (!digest(source.downloadedSha256)||source.downloadedSha256.toLowerCase()!==computed.toLowerCase())){
    return {ok:false,fields:failedCache(computed)};
  }
  return downloadedCache(source,{path:source.downloadPath,sha256:computed,verified:true});
}
/** An unavailable check must not keep presenting previously verified evidence. */
export function uncheckedCache(source:CacheFields):CacheFields{
  return {...cacheFields(source),hashVerified:undefined,verificationStatus:"pending",signatureStatus:"unavailable",signatureIdentity:undefined};
}
export function downloadVerificationFailure(message:string):CacheFields|undefined{
  const match=message.match(/failed SHA-256 verification\. Expected [a-f0-9]{64}, got ([a-f0-9]{64})\./i);
  return match?failedCache(match[1]):undefined;
}
