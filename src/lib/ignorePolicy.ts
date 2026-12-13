type IgnorePolicy={ignoreIndefinitely?:unknown;ignoredUntil?:unknown};
import {evidenceTimestamp as ignoreTimestamp} from "./timestampEvidence.ts";
export {evidenceTimestamp as ignoreTimestamp} from "./timestampEvidence.ts";
export function isIgnored(source:IgnorePolicy|null|undefined,now:Date=new Date()):boolean{
  if(!source)return false;
  if(source.ignoreIndefinitely!=null&&source.ignoreIndefinitely!==false)return true;
  if(source.ignoredUntil==null)return false;
  const until=ignoreTimestamp(source.ignoredUntil);
  return until===undefined||!Number.isFinite(now.getTime())||now.getTime()<until;
}
export function isIgnoreExpired(source:IgnorePolicy|null|undefined,now:Date=new Date()):boolean{
  if(!source||source.ignoreIndefinitely!=null&&source.ignoreIndefinitely!==false)return false;
  const until=ignoreTimestamp(source.ignoredUntil);
  return until!==undefined&&Number.isFinite(now.getTime())&&now.getTime()>=until;
}

export function getIgnoredApps<T extends IgnorePolicy>(sources:T[],now:Date=new Date()):T[]{
  return (sources??[]).filter(source=>isIgnored(source,now));
}
export function getActiveApps<T extends IgnorePolicy>(sources:T[],now:Date=new Date()):T[]{
  return (sources??[]).filter(source=>!isIgnored(source,now));
}
