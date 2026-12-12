import type {HistoryEntry} from "./operationHistory.ts";

/** Finalize only the exact pending attempt. Never silently replace another
 * operation or reinterpret a lost journal write as successful completion. */
export function finishHistoryAttempt(entries:readonly HistoryEntry[],id:string,final:HistoryEntry):HistoryEntry[]{
  const indices=entries.flatMap((entry,index)=>entry.id===id?[index]:[]);
  if(indices.length!==1)throw Error("Operation history attempt is missing or ambiguous.");
  const old=entries[indices[0]];
  if(!["completed","installer-opened","verified","failed","cancelled","downloaded","reconciliation-required"].includes(final.outcome)||
     old.outcome!=="reconciliation-required"||old.sourceId!==final.sourceId||old.operation!==final.operation||
     old.sourceRef!==final.sourceRef||old.installationBinding!==final.installationBinding||old.from!==final.from||old.fromRevision!==final.fromRevision||old.toRevision!==final.toRevision||(old.to!==undefined&&old.to!==final.to))throw Error("Operation history attempt does not match the reviewed operation.");
  return entries.map((entry,index)=>index===indices[0]?{...final,id:old.id,at:old.at}:entry);
}
