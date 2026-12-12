/** Observed native version text is an exact comparison identity, not argv. */
export function nativeDisplayVersion(value:unknown):value is string{
  if(typeof value!=="string"||!value.length||value.trim()!==value||new TextEncoder().encode(value).length>256||/[\x00-\x1f\x7f-\x9f]/.test(value))return false;
  try{encodeURIComponent(value);return true;}catch{return false;}
}
/** Only versions interpolated into a native command use this narrower syntax. */
export function nativeVersionValid(value:unknown):value is string{
  return nativeDisplayVersion(value)&&/^[A-Za-z0-9][A-Za-z0-9.+~:_-]*$/.test(value);
}
export function nativeOperationVersionValid(value:unknown,usedAsArgument:boolean):value is string{
  return usedAsArgument?nativeVersionValid(value):nativeDisplayVersion(value);
}
