// Exact version identity is separate from normalized comparison and command arguments.
export const maxSkippedVersions=1000;
export function validVersionIdentity(value:unknown):value is string{
  if(typeof value!=="string"||!value.trim()||/[\x00-\x1f\x7f-\x9f]/.test(value)||new TextEncoder().encode(value).length>1024)return false;
  try{encodeURIComponent(value);return true;}catch{return false;}
}
export function validSkippedVersions(value:unknown):value is string[]{
  return Array.isArray(value)&&value.length<=maxSkippedVersions&&value.every(validVersionIdentity)&&new Set(value).size===value.length;
}
export type ExactVersionPolicy={pinnedVersion?:string;skippedVersion?:string;skippedVersions?:string[]};
export function validExactVersionPolicy(source:ExactVersionPolicy):boolean{
  return (source.pinnedVersion===undefined||validVersionIdentity(source.pinnedVersion))&&
    (source.skippedVersion===undefined||source.skippedVersion===""||validVersionIdentity(source.skippedVersion))&&
    (source.skippedVersions===undefined||validSkippedVersions(source.skippedVersions));
}
