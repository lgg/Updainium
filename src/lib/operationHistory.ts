import type { TrackedSource } from "./catalog.ts";
import type { OperationKind } from "./operationCoordinator.ts";
import {nativeRevisionValid} from "./packageIdentity.ts";
import { versionsEqual } from "./versionComparison.ts";
export const historyLimit=200;
const kinds=["install","update","rollback","uninstall","predownload","self-update"] as const;
const outcomes=["completed","installer-opened","verified","failed","cancelled","downloaded","reconciliation-required"] as const;
export type OperationOutcome=typeof outcomes[number];
export type HistoryEntry={id:string;sourceId:string;sourceRef?:string;installationBinding?:string;operation:OperationKind;outcome:OperationOutcome;at:number;from?:string;to?:string;fromRevision?:string;toRevision?:string;errorCode?:string};
const codes=["checksum","network","rate-limit","permission","conflict","running","unsupported","cancelled","other"] as const;
function safeLabel(value:unknown,maxLength=128):string|undefined{
  if(typeof value!=="string"||!value||value.length>maxLength||/[\u0000-\u001f\u007f]/.test(value)||/https?:|(?:gh[pousr]_|github_pat_|Bearer\s)|(?:token|secret|password)\s*[:=]/i.test(value))return undefined;
  return value;
}
export function historySource(source:TrackedSource):string|undefined{
  const identity=source.packageIdentity;
  if(identity)return safeLabel([identity.manager,identity.source,identity.id,identity.scope,identity.variant].filter(Boolean).join(" / "),1024);
  let name=source.repo;
  if(source.url){
    try{
      const url=new URL(source.url);
      if(url.protocol!=="https:"||url.username||url.password||url.search||url.hash)return undefined;
      name=url.host+url.pathname.replace(/\/$/,"");
    }catch{return undefined;}
  }
  return safeLabel(source.privateProvider?source.privateProvider+" / "+name:name,1024);
}
export function directInstallationBinding(source:TrackedSource):string|null{
  if(source.packageIdentity||source.portableDirectory)return null;
  return safeLabel(source.appIdentifier,256)??null;
}
export function pendingInstaller(entries:readonly HistoryEntry[],source:TrackedSource):HistoryEntry|undefined{
  const reference=historySource(source);
  if(!reference||source.packageIdentity||source.portableDirectory)return undefined;
  const last=[...entries].reverse().find(item=>item.sourceId===source.id&&item.operation!=="predownload");
  return last&&last.outcome==="installer-opened"&&last.sourceRef===reference&&entries.filter(entry=>entry.id===last.id).length===1?last:undefined;
}
export function historyError(error:unknown):string{
  const text=error instanceof Error?error.message:String(error);
  if(/cancel/i.test(text))return "cancelled";
  if(/sha-256|checksum|digest|verification/i.test(text))return "checksum";
  if(/rate.limit|429/i.test(text))return "rate-limit";
  if(/network|timed out|connection|download interrupted/i.test(text))return "network";
  if(/access denied|permission|not writable/i.test(text))return "permission";
  if(/conflict|overwrite|modified|recovery/i.test(text))return "conflict";
  if(/running|close the/i.test(text))return "running";
  if(/unsupported|not supported/i.test(text))return "unsupported";
  return "other";
}
// Preserve unresolved intent and the latest still-unverified installer per source.
// If every slot is protected, fail before a new operation rather than lose evidence.
export function retainHistory(entries:readonly HistoryEntry[]):HistoryEntry[]{
  if(entries.length<=historyLimit)return [...entries];
  const latest=new Map<string,number>();
  entries.forEach((entry,index)=>{if(entry.operation!=="predownload")latest.set(entry.sourceId,index);});
  const protectedIndices=new Set<number>();
  entries.forEach((entry,index)=>{
    if(entry.outcome==="reconciliation-required"||
      latest.get(entry.sourceId)===index&&(entry.outcome==="installer-opened"||entry.operation==="self-update"&&entry.outcome==="downloaded"))protectedIndices.add(index);
  });
  if(protectedIndices.size>historyLimit)throw Error("Operation history is full of unresolved attempts. Reconcile them before starting another operation.");
  let free=historyLimit-protectedIndices.size;
  const keep=new Set(protectedIndices);
  for(let i=entries.length-1;i>=0&&free>0;i--)if(!keep.has(i)){keep.add(i);free--;}
  return entries.filter((_,index)=>keep.has(index));
}
export function appendHistory(entries:readonly HistoryEntry[],entry:HistoryEntry):HistoryEntry[]{
  const next=retainHistory([...entries,entry]);
  if(!next.includes(entry))throw Error("Operation history is full of unresolved attempts.");
  return next;
}
function revisionPair(from:unknown,to:unknown,operation:unknown):{fromRevision?:string;toRevision?:string}{
  if(operation==="uninstall"&&to===undefined&&typeof from==="string"&&["flatpak","snap"].some(manager=>nativeRevisionValid(manager,from)))return {fromRevision:from};
  if(operation!=="update")return {};
  if(typeof from==="string"&&typeof to==="string"&&from!==to&&["flatpak","snap"].some(manager=>nativeRevisionValid(manager,from)&&nativeRevisionValid(manager,to)))return {fromRevision:from,toRevision:to};
  return {};
}
export function normalizeHistory(input:unknown):HistoryEntry[]{
  if(!Array.isArray(input))return [];
  const entries:HistoryEntry[]=input.flatMap(raw=>{
    if(!raw||typeof raw!=="object"||typeof raw.id!=="string"||!safeLabel(raw.id)||!safeLabel(raw.sourceId)||!kinds.includes(raw.operation)||!outcomes.includes(raw.outcome)||typeof raw.at!=="number"||!Number.isSafeInteger(raw.at)||raw.at<0||raw.at>8640000000000000)return [];
    return [{id:raw.id,sourceId:raw.sourceId,sourceRef:safeLabel(raw.sourceRef,1024),installationBinding:safeLabel(raw.installationBinding,256),operation:raw.operation,outcome:raw.outcome,at:raw.at,from:safeLabel(raw.from,1024),to:safeLabel(raw.to,1024),...revisionPair(raw.fromRevision,raw.toRevision,raw.operation),errorCode:codes.includes(raw.errorCode)?raw.errorCode:undefined} as HistoryEntry];
  });
  return retainHistory(entries);
}
export function historyEntry(source:TrackedSource,operation:OperationKind,outcome:OperationOutcome,from?:string|null,to?:string|null,error?:unknown):HistoryEntry{
  return {id:crypto.randomUUID(),sourceId:safeLabel(source.id)??"unknown",sourceRef:historySource(source),installationBinding:directInstallationBinding(source)??undefined,operation,outcome,at:Date.now(),from:safeLabel(from,1024),to:safeLabel(to,1024),...(source.packageIdentity?revisionPair(source.nativeInstalledRevision,operation==="update"?source.nativeTargetRevision:undefined,operation):{}),errorCode:error===undefined?undefined:historyError(error)};
}
/** Native package versions and managed release identities are exact; ordinary
 * installers may report an equivalent normalized display version. */
export function reconcileHistory(entries:HistoryEntry[],sourceId:string,detected:string,sourceRef?:string,exactVersion=false,expectedBinding?:string|null):HistoryEntry[]{
  const last=[...entries].reverse().find(item=>item.sourceId===sourceId&&item.operation!=="predownload");
  const equal=(left:string,right:string)=>exactVersion?left===right:versionsEqual(left,right);
  if(!last||entries.filter(entry=>entry.id===last.id).length!==1||!sourceRef||sourceRef!==last.sourceRef||(!exactVersion&&expectedBinding!==undefined&&(!expectedBinding||last.installationBinding!==expectedBinding))||!(last.outcome==="installer-opened" || (last.operation==="self-update"&&last.outcome==="downloaded"))||!last.to||!equal(last.to,detected)|| (last.from && equal(last.from,detected)))return entries;
  return appendHistory(entries,{...last,id:crypto.randomUUID(),at:Date.now(),outcome:"verified"});
}
