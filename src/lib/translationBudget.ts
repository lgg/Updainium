import {MAX_RECORD_BYTES,parseRecords,resolveRoute} from "./translationMetadata.ts";
export const MAX_PIPELINE_BYTES=512*1024*1024;
export const MANIFEST_TTL=24*60*60*1000;
export type CachedManifest={body:string;fetchedAt:number};
export function reviewedManifest(value:unknown,src:string,trg:string,now=Date.now()):CachedManifest|undefined{
 if(!value||typeof value!=="object")return;
 const row=value as Partial<CachedManifest>;
 if(typeof row.body!=="string"||new TextEncoder().encode(row.body).length>MAX_RECORD_BYTES||
    typeof row.fetchedAt!=="number"||!Number.isSafeInteger(row.fetchedAt)||row.fetchedAt<=0||row.fetchedAt>now)return;
 try{if(!parseRecords(row.body).length)return;resolveRoute(row.body,src,trg);return {body:row.body,fetchedAt:row.fetchedAt};}catch{return;}
}
export class PipelineBudget{
 private used=0;
 get remaining(){return MAX_PIPELINE_BYTES-this.used;}
 consume(bytes:number){if(!Number.isSafeInteger(bytes)||bytes<=0||bytes>this.remaining)throw Error("Translation pipeline exceeds aggregate model budget.");this.used+=bytes;}
}
