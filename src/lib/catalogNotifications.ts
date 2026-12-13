// Notification claims are device-local. Never include a catalog URL or entry name
// in OS notifications, and never notify for an unreviewed baseline.
export async function catalogNotificationClaim(input:{
  enabled:boolean;fresh:boolean;added:readonly string[];catalog:unknown;previous?:string;
}):Promise<{revision:string;count:number}|undefined>{
  if(!input.enabled||!input.fresh||!input.added.length)return;
  const keys=[...new Set(input.added)].sort();
  if(keys.length>1000||keys.some(k=>typeof k!=="string"||!k||k.length>161))return;
  const encoded=new TextEncoder().encode(JSON.stringify([input.catalog,keys]));
  if(encoded.length>1024*1024)return;
  const bytes=new Uint8Array(await crypto.subtle.digest("SHA-256",encoded));
  const revision=Array.from(bytes,b=>b.toString(16).padStart(2,"0")).join("");
  if(revision===input.previous)return;
  return {revision,count:keys.length};
}

/** Claim is persisted before delivery. A failure is visible but cannot cause a
 * duplicate notification on retry; do not leak the OS error or private feed. */
export async function deliverCatalogNotification(claim:{count:number},notify:(count:number)=>Promise<void>):Promise<void>{
  try{await notify(claim.count);}
  catch{throw Error("Catalog refreshed, but notification delivery failed. Review new entries in Catalogs.");}
}

// Persist pending before attempting notification; "uncertain" is a dispatch
// intent, not proof the operating system displayed it. Never replay it blindly.
export type NotificationIntent={revision:string;count:number;state:"pending"|"uncertain"};
export function parseNotificationIntent(value:unknown):NotificationIntent|undefined{
 if(!value||typeof value!=="object")return;
 const row=value as Partial<NotificationIntent>;
 if(typeof row.revision!=="string"||!/^[a-f0-9]{64}$/.test(row.revision)||typeof row.count!=="number"||
    !Number.isInteger(row.count)||row.count<1||row.count>1000||(row.state!=="pending"&&row.state!=="uncertain"))return;
 return {revision:row.revision,count:row.count,state:row.state};
}
export function nextNotificationIntent(previous:NotificationIntent|undefined,claim:{revision:string;count:number}|undefined):NotificationIntent|undefined{
 if(!claim||previous?.revision===claim.revision)return previous;
 // Keep unresolved dispatch evidence until the user reviews it. A new
 // revision remains visible in the ordinary catalog diff.
 if(previous?.state==="uncertain")return previous;
 return {...claim,state:"pending"};
}

/** Persist a dispatch intent before irreversible OS handoff. A failed
 * dispatch or acknowledgement leaves the intent available for review. */
export async function handoffNotification<C,R>(
  claim:()=>Promise<C>,dispatch:(claim:C)=>Promise<R>,
  acknowledge:(claim:C,result:R)=>Promise<void>,
):Promise<R>{
  const intent=await claim();
  const result=await dispatch(intent);
  await acknowledge(intent,result);
  return result;
}
