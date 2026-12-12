import {observeSyncChange,type SyncConfig} from "./gistSyncConfig.ts";
import {gistDigest,gistRevision,gistWritePaused} from "./gistSyncJournal.ts";

export function syncDecision(local:string,remote:string,base?:string):"synced"|"upload"|"review"|"incoming"|"conflict"{
  if(local===remote)return "synced";
  if(!base)return "review";
  if(remote===base)return "upload";
  if(local===base)return "incoming";
  return "conflict";
}

export type SyncSnapshot={revision:string;content:string};
export type SyncCycleDependencies={
  active:()=>boolean;
  now:()=>number;
  account:()=>Promise<{login:string}|null>;
  local:()=>Promise<string>;
  snapshot:()=>Promise<SyncSnapshot>;
  beginWrite:(content:string,revision:string)=>Promise<void>;
  upload:(content:string,revision:string)=>Promise<string>;
  hash:(content:string)=>Promise<string>;
  privateSources:(content:string)=>boolean;
};
/** One bounded sync cycle. All I/O is injected so conflict and cancellation behavior can be tested without GitHub. */
export async function syncCycle(config:SyncConfig,deps:SyncCycleDependencies,debounce=false):Promise<Partial<SyncConfig>|undefined>{
  const {active,now,account,local,snapshot,beginWrite,upload,hash,privateSources}=deps;
  if(!active())return;
  let writeAttempted=false;
  try{
    const signedIn=await account();
    if(!active())return;
    if(signedIn?.login.toLowerCase()!==config.login)throw new Error("Sign in to the selected GitHub account.");
    const content=await local();
    if(!active())return;
    if(!config.allowPrivateSources&&privateSources(content))throw new Error("Private repository identities require separate Gist synchronization consent.");
    const localHash=await hash(content);
    if(!active())return;
    if(debounce){
      const observation=observeSyncChange(config,localHash,now());
      if(!observation.ready)return {pendingChange:observation.pendingChange,status:"idle",failures:0,error:undefined};
    }
    const remote=await snapshot();
    if(!active())return;
    if(!gistRevision(remote.revision))throw new Error("Invalid Gist revision.");
    if(!config.allowPrivateSources&&privateSources(remote.content))throw new Error("Private repository identities require separate Gist synchronization consent.");
    const remoteHash=await hash(remote.content);
    if(!active())return;
    const decision=syncDecision(localHash,remoteHash,config.baselineHash);
    const checked=now();
    if(decision==="synced"){
      // A local edit while fetching the remote is not evidence that the
      // current catalog matches it. Never establish an initial/paused
      // baseline from a superseded local projection.
      const currentContent=await local();
      if(!active())return;
      if(!config.allowPrivateSources&&privateSources(currentContent))throw Error("Private repository identities require separate Gist synchronization consent.");
      const currentHash=await hash(currentContent);
      if(!active())return;
      if(currentHash!==localHash){
        if(!config.baselineHash||gistWritePaused(config.status)||config.pendingWrite)return {status:"review",lastChecked:checked,failures:0,error:undefined};
        return {status:"idle",lastChecked:checked,failures:0,error:undefined,...(gistDigest(currentHash)&&currentHash!==config.baselineHash?{pendingChange:{hash:currentHash,observedAt:now()}}:{})};
      }
      return {baselineHash:localHash,baselineRevision:remote.revision,pendingWrite:undefined,lastChecked:checked,lastSync:checked,status:"synced",failures:0,error:undefined};
    }
    if(config.status==="writing"||config.pendingWrite)return {status:"review",pendingWrite:undefined,lastChecked:checked,failures:0,error:undefined};
    if(decision!=="upload")return {status:decision,lastChecked:checked,failures:0,error:undefined};
    if(gistWritePaused(config.status)||!gistRevision(config.baselineRevision))return {status:"review",lastChecked:checked,failures:0,error:undefined};
    // The portable projection intentionally ignores timestamps, unknown fields and local IDs.
    // Equality of that projection is not permission to overwrite a newer Git revision.
    if(remote.revision.toLowerCase()!==config.baselineRevision.toLowerCase()){
      return {status:"review",lastChecked:checked,failures:0,error:"Gist revision changed since the synchronized baseline. Review before uploading."};
    }
    const latest=await local();
    if(!active())return;
    const latestHash=await hash(latest);
    if(!active())return;
    if(latestHash!==localHash)return {status:"idle",lastChecked:checked,failures:0,error:undefined,...(debounce?{pendingChange:{hash:latestHash,observedAt:now()}}:{})};
    writeAttempted=true;
    // Persist uncertainty before issuing the native request. A cancelled UI
    // generation or crashed process cannot erase the pending write review.
    await beginWrite(content,remote.revision);
    if(!active())return;
    const afterReview=await local();
    if(!active())return;
    const afterReviewHash=await hash(afterReview);
    if(!active())return;
    if(afterReviewHash!==localHash)return {status:"idle",pendingWrite:undefined,lastChecked:now(),failures:0,error:undefined,...(debounce?{pendingChange:{hash:afterReviewHash,observedAt:now()}}:{})};
    const writtenRevision=await upload(content,remote.revision);
    if(!active())return;
    if(!gistRevision(writtenRevision))throw Error("Gist write did not return an exact verified revision.");
    const confirmed=await snapshot();
    if(!active())return;
    if(!config.allowPrivateSources&&privateSources(confirmed.content))throw Error("Private repository identities require separate Gist synchronization consent.");
    const confirmedHash=await hash(confirmed.content);
    if(!active())return;
    if(!gistRevision(confirmed.revision)||confirmedHash!==localHash)return {status:"conflict",pendingWrite:undefined,lastChecked:checked,failures:0,error:undefined};
    if(confirmed.revision.toLowerCase()!==writtenRevision.toLowerCase())return {status:"review",pendingWrite:undefined,lastChecked:checked,failures:0,error:"Gist changed again after the verified write. Review the latest revision."};
    const currentContent=await local();
    if(!active())return;
    const privateBlocked=!config.allowPrivateSources&&privateSources(currentContent);
    const currentHash=await hash(currentContent);
    if(!active())return;
    const baseline={baselineHash:localHash,baselineRevision:confirmed.revision,pendingWrite:undefined,lastChecked:checked,lastSync:now(),failures:0};
    if(privateBlocked)return {...baseline,status:"error",error:"Private repository identities require separate Gist synchronization consent."};
    if(currentHash!==localHash)return {...baseline,status:"idle",error:undefined,...(gistDigest(currentHash)?{pendingChange:{hash:currentHash,observedAt:now()}}:{})};
    return {...baseline,status:"synced",error:undefined};
  }catch(cause){
    if(!active())return;
    return {status:writeAttempted||gistWritePaused(config.status)||config.pendingWrite?"review":"error",pendingWrite:undefined,lastChecked:now(),failures:Math.min(10,(config.failures??0)+1),error:(cause instanceof Error?cause.message:String(cause)).slice(0,256)};
  }
}
