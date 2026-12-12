import type {HistoryEntry} from "./operationHistory.ts";
import {finishHistoryAttempt} from "./historyJournal.ts";
export type NativeCompletionRecord={
 attemptId:string;sourceId:string;identity:{manager:string;source:string;id:string;scope:string;variant?:string|null};
 kind:"install"|"update"|"uninstall";from?:string|null;to?:string|null;fromRevision?:string|null;toRevision?:string|null;
 verifiedCompletion?:{installedVersion:string|null;at:number}|null;
};
const exact=(value:unknown,expected:unknown)=>(value??undefined)===(expected??undefined);
/** Commit only the exact attempt that native postflight verified. Historical
 * completion is not a fresh observation of the currently installed package. */
export function applyVerifiedNativeCompletion(entries:readonly HistoryEntry[],record:NativeCompletionRecord):HistoryEntry[]{
 const verified=record.verifiedCompletion;
 if(!verified||!Number.isSafeInteger(verified.at)||verified.at<=0||
    (record.kind==="uninstall"?verified.installedVersion!==null:typeof verified.installedVersion!=="string"||!verified.installedVersion))throw Error("Native verified completion is invalid.");
 const {manager,source,id,scope,variant}=record.identity;
 const reference=[manager,source,id,scope,...(variant?[variant]:[])].join(" / ");
 const matching=entries.filter(entry=>entry.id===record.attemptId);
 if(matching.length!==1)throw Error("Native history attempt is missing or ambiguous.");
 const old=matching[0],target=record.to??verified.installedVersion??undefined;
 if(old.sourceId!==record.sourceId||old.sourceRef!==reference||old.operation!==record.kind||
    !exact(old.from,record.from)||!exact(old.fromRevision,record.fromRevision)||!exact(old.toRevision,record.toRevision))throw Error("Native history binding changed.");
 if(old.outcome==="completed"&&exact(old.to,target))return [...entries];
 if(old.outcome!=="reconciliation-required"||!exact(old.to,record.to))throw Error("Native history review changed.");
 return finishHistoryAttempt(entries,old.id,{...old,to:target,outcome:"completed",errorCode:undefined});
}
