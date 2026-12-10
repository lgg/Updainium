import {lifecycleAllowed} from "./trackedAuthority.ts";
import {executionBinding} from "./sourceAuthorization.ts";
import {validSourceId} from "./sourceId.ts";
import type { TrackedSource } from "./catalog";

export const updateCheckIntervals = ["disabled", "hourly", "daily", "weekly", "monthly"] as const;
export type UpdateCheckInterval = (typeof updateCheckIntervals)[number];

const intervalMs: Record<Exclude<UpdateCheckInterval, "disabled">, number> = {
  hourly: 60 * 60 * 1000,
  daily: 24 * 60 * 60 * 1000,
  weekly: 7 * 24 * 60 * 60 * 1000,
  monthly: 30 * 24 * 60 * 60 * 1000,
};

export function normalizeUpdateCheckInterval(value: unknown): UpdateCheckInterval {
  return (updateCheckIntervals as readonly unknown[]).includes(value)
    ? (value as UpdateCheckInterval)
    : "disabled";
}

export function isUpdateCheckDue(
  interval: UpdateCheckInterval,
  lastCheckedAt: number | undefined,
  now: number,
): boolean {
  if (interval === "disabled") return false;
  if (lastCheckedAt === undefined) return true;
  return lastCheckedAt > now || now - lastCheckedAt >= intervalMs[interval];
}

export function availableUpdateSignature(updates: TrackedSource[]): string {
  return updates
    .map((source) => `${source.id}@${source.version}`)
    .sort()
    .join("|");
}

export type AppUpdatePreference = { interval?: UpdateCheckInterval; notify?: boolean; prefetch?: boolean };
export function appUpdatePreference(value: unknown): AppUpdatePreference {
  const raw = value && typeof value === "object" ? value as Record<string,unknown> : {};
  return { interval: raw.interval === undefined ? undefined : normalizeUpdateCheckInterval(raw.interval),
    notify: typeof raw.notify === "boolean" ? raw.notify : undefined, prefetch:typeof raw.prefetch === "boolean" ? raw.prefetch : undefined };
}
export function patchAppUpdatePreference(input:unknown,id:string,patch:AppUpdatePreference):Record<string,unknown>{
  const record=(value:unknown):value is Record<string,unknown>=>!!value&&typeof value==="object"&&!Array.isArray(value);
  const checks=record(input)?input:{};
  const apps=record(checks.apps)?checks.apps:{};
  const value={...appUpdatePreference(Object.hasOwn(apps,id)?apps[id]:undefined),...patch};
  return {...checks,apps:{...apps,[id]:value}};
}
export function scheduledSourceDue(source: TrackedSource, pref: AppUpdatePreference, global: UpdateCheckInterval, lastAttempt: unknown, now: number): boolean {
  const previous = typeof lastAttempt === "number" && Number.isFinite(lastAttempt) && lastAttempt>0 ? lastAttempt : undefined;
  return isUpdateCheckDue(pref.interval ?? global,previous,now);
}
export function newNotificationOffers(updates: TrackedSource[], previous: Record<string,string>): TrackedSource[] {
  return updates.filter(source=>!Object.hasOwn(previous,source.id) || previous[source.id] !== (source.releaseTag || source.version));
}

export function needsVerifiedPrefetch(source: TrackedSource): boolean {
  if(source.packageIdentity||source.trackingOnly||!lifecycleAllowed(source))return false;
  const digest=source.sha256?.toLowerCase();
  if(!digest || !/^[a-f0-9]{64}$/.test(digest) || !source.assetUrl || source.releaseCheckSucceeded!==true || source.verificationStatus==="failed" || source.hashVerified===false)return false;
  return !(source.downloadPath && source.hashVerified===true && source.downloadedSha256?.toLowerCase()===digest);
}


/** Merge observations into the latest catalog transaction. A removed or rebound
 * source must not inherit the previous binding's attempt or notification. */
export function mergeScheduleRecords(
  input:unknown, current:readonly TrackedSource[], key:"attempts"|"notified",
  observations:readonly {source:TrackedSource;value:number|string}[], now=Date.now(),
):Record<string,unknown>{
  const record=(value:unknown):value is Record<string,unknown>=>!!value&&typeof value==="object"&&!Array.isArray(value);
  const checks=record(input)?input:{};
  const previous=record(checks[key])?checks[key]:{};
  const valid=(value:unknown):value is number|string=>key==="attempts"
    ?typeof value==="number"&&Number.isSafeInteger(value)&&value>0&&value<=8640000000000000
    :typeof value==="string"&&value.length>0&&value.length<=1024&&!/[\x00-\x1f\x7f]/.test(value);
  const rows=new Map(current.filter(row=>validSourceId(row.id)).map(row=>[row.id,row]));
  const next=new Map<string,number|string>();
  for(const id of rows.keys()){
    const value=Object.hasOwn(previous,id)?previous[id]:undefined;
    if(valid(value))next.set(id,value);
  }
  for(const {source,value} of observations){
    const row=rows.get(source.id);
    if(!row||!valid(value)||executionBinding(row)!==executionBinding(source))continue;
    const old=next.get(source.id);
    if(key==="attempts"&&typeof old==="number"&&typeof value==="number"&&old<=now&&old>value)continue;
    next.set(source.id,value);
  }
  return {...checks,[key]:Object.fromEntries(next)};
}

/** A successful status from an earlier check or another source binding is not
 * evidence that this scheduled attempt completed. */
export function freshScheduledObservation(
  target:TrackedSource, observed:TrackedSource|undefined, attemptedAt:number|undefined, now=Date.now(),
):boolean{
  if(!observed||observed.id!==target.id||executionBinding(observed)!==executionBinding(target)||
     attemptedAt===undefined||!Number.isSafeInteger(attemptedAt)||attemptedAt<=0||observed.releaseCheckSucceeded!==true)return false;
  const checked=Date.parse(observed.checkedAt);
  return Number.isFinite(checked)&&checked>=attemptedAt&&checked<=now;
}
