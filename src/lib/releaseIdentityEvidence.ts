import {validReviewTag} from "./releaseReview.ts";

export function validReleaseFlags(value:Record<string,unknown>):boolean{
  return ["draft","prerelease"].every(key=>value[key]===undefined||value[key]===null||typeof value[key]==="boolean");
}

/** Duplicated exact release identities are ambiguous, even if a single entry
 * has a compatible asset. Do not select the first payload occurrence. */
export function uniquePublishedReleases<T>(rows:readonly T[],release:(row:T)=>{tag_name?:string;draft?:boolean;prerelease?:boolean}):T[]{
  const counts=new Map<string,number>();
  for(const row of rows){
    const tag=release(row).tag_name;
    if(validReviewTag(tag))counts.set(tag,(counts.get(tag)??0)+1);
  }
  return rows.filter(row=>{
    const value=release(row);
    return validReviewTag(value.tag_name)&&counts.get(value.tag_name)===1&&value.draft!==true&&validReleaseFlags(value);
  });
}
