import {validSourceId} from "./sourceId.ts";

export function validReviewTag(tag:unknown):tag is string{
  if(typeof tag!=="string"||!tag.trim()||tag==="."||tag===".."||/[\x00-\x1f\x7f-\x9f]/.test(tag)||new TextEncoder().encode(tag).length>1024)return false;
  try{encodeURIComponent(tag);return true;}catch{return false;}
}

export function externalReleaseReview(payload:string|null):{id:string;tag:string}{
  const raw:unknown=JSON.parse(payload??"null");
  if(!raw||typeof raw!=="object"||Array.isArray(raw))throw Error("Invalid release review.");
  const value=raw as Record<string,unknown>;
  if(Object.keys(value).length!==2||!Object.hasOwn(value,"id")||!Object.hasOwn(value,"tag")||!validSourceId(value.id)||!validReviewTag(value.tag))throw Error("Invalid release review.");
  return {id:value.id,tag:value.tag};
}
