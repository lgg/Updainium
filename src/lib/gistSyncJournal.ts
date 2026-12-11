/** Local-only durable authorization for one exact Gist content/revision pair.
 * It survives cancellation or restart and never grants another automatic write.
 */
export type PendingGistWrite={revision:string;contentHash:string;startedAt:number};
export const gistRevision=(value:unknown):value is string=>typeof value==="string"&&value.length===40&&/^[a-f0-9]{40}$/i.test(value);
export const gistDigest=(value:unknown):value is string=>typeof value==="string"&&value.length===64&&/^[a-f0-9]{64}$/.test(value);
export function parsePendingGistWrite(value:unknown):PendingGistWrite|undefined{
  if(!value||typeof value!=="object"||Array.isArray(value))return;
  const row=value as Record<string,unknown>;
  if(!gistRevision(row.revision)||!gistDigest(row.contentHash)||typeof row.startedAt!=="number"||
     !Number.isSafeInteger(row.startedAt)||row.startedAt<=0||row.startedAt>8640000000000000)return;
  return {revision:row.revision,contentHash:row.contentHash,startedAt:row.startedAt};
}
export function normalizeGistJournal(status:unknown,pending:unknown):{status:unknown;pendingWrite?:PendingGistWrite}{
  if(status!=="writing"&&pending===undefined)return {status};
  const reviewed=parsePendingGistWrite(pending);
  return status==="writing"&&reviewed?{status,pendingWrite:reviewed}:{status:"review"};
}
export function gistWritePaused(status:unknown):boolean{
  return status==="review"||status==="incoming"||status==="conflict"||status==="writing";
}
export async function prepareGistWrite(content:string,revision:string,now:number):Promise<PendingGistWrite>{
  if(!gistRevision(revision)||!Number.isSafeInteger(now)||now<=0||now>8640000000000000)throw Error("Invalid Gist write review.");
  const bytes=new TextEncoder().encode(content);
  if(!bytes.length||bytes.length>5*1024*1024)throw Error("Invalid Gist backup size.");
  const hash=await crypto.subtle.digest("SHA-256",bytes);
  return {revision,contentHash:Array.from(new Uint8Array(hash),byte=>byte.toString(16).padStart(2,"0")).join(""),startedAt:now};
}
