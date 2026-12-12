import type {SyncConfig} from "./gistSyncConfig.ts";
import {gistRevision,gistDigest} from "./gistSyncJournal.ts";

type ManualConfirmationDeps={
 active:()=>boolean;
 now:()=>number;
 snapshot:()=>Promise<{revision:string;content:string}>;
 local:()=>Promise<string>;
 hash:(content:string)=>Promise<string>;
 privateSources:(content:string)=>boolean;
};

/** A completed manual upload confirms the exact uploaded revision, not the
 * mutable local catalog observed when the user eventually receives the result. */
export async function confirmManualGistWrite(config:SyncConfig,content:string,writtenRevision:string|null|undefined,deps:ManualConfirmationDeps):Promise<Partial<SyncConfig>|undefined>{
 if(!deps.active())return;
 if(!gistRevision(writtenRevision))throw Error("Manual backup has no verified write revision.");
 const remote=await deps.snapshot();
 if(!deps.active())return;
 if(!gistRevision(remote.revision)||remote.revision.toLowerCase()!==writtenRevision.toLowerCase())throw Error("The verified Gist write revision changed or is unavailable.");
 const [uploadedHash,remoteHash]=await Promise.all([deps.hash(content),deps.hash(remote.content)]);
 if(!deps.active())return;
 if(!gistDigest(uploadedHash)||!gistDigest(remoteHash))throw Error("Invalid Gist backup hash.");
 const checked=deps.now();
 if(uploadedHash!==remoteHash)return {status:"conflict",pendingWrite:undefined,lastChecked:checked,failures:0,error:undefined};
 const currentContent=await deps.local();
 if(!deps.active())return;
 const privateBlocked=!config.allowPrivateSources&&(deps.privateSources(remote.content)||deps.privateSources(currentContent));
 const currentHash=await deps.hash(currentContent);
 if(!deps.active())return;
 if(!gistDigest(currentHash))throw Error("Invalid local backup hash.");
 const baseline={baselineHash:uploadedHash,baselineRevision:remote.revision,pendingWrite:undefined,lastChecked:checked,lastSync:deps.now(),failures:0};
 if(privateBlocked)return {...baseline,status:"error",error:"Private repository identities require separate Gist synchronization consent."};
 if(currentHash!==uploadedHash)return {...baseline,status:"idle",error:undefined,pendingChange:{hash:currentHash,observedAt:deps.now()}};
 return {...baseline,status:"synced",error:undefined};
}
