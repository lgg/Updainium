import {validVersionIdentity} from "./versionIdentity.ts";
import {automaticDigest} from "./automaticConsent.ts";
import {lifecycleAllowed} from "./lifecycleAuthority.ts";
import {isIgnored} from "./ignorePolicy.ts";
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
  const selected=normalizeUpdateCheckInterval(interval);
  if (selected === "disabled"||!Number.isSafeInteger(now)||now<0||now>8640000000000000) return false;
  if (lastCheckedAt === undefined||!Number.isSafeInteger(lastCheckedAt)||lastCheckedAt<=0) return true;
  return lastCheckedAt > now || now - lastCheckedAt >= intervalMs[selected];
}

export function availableUpdateSignature(updates: TrackedSource[]): string {
  return updates.length?JSON.stringify(updates.map(source=>JSON.stringify([source.id,source.releaseTag||source.version])).sort()):"";
}

export type AppUpdatePreference = { interval?: UpdateCheckInterval; notify?: boolean; prefetch?: boolean };
export function appUpdatePreference(value: unknown): AppUpdatePreference {
  if(value==null)return {};
  if(typeof value!=="object"||Array.isArray(value))return {interval:"disabled",notify:false,prefetch:false};
  const raw=value as Record<string,unknown>;
  return { interval: raw.interval === undefined ? undefined : normalizeUpdateCheckInterval(raw.interval),
    notify: raw.notify==null?undefined:raw.notify===true,
    prefetch: raw.prefetch==null?undefined:raw.prefetch===true };
}
export function patchAppUpdatePreference(input:unknown,id:string,patch:AppUpdatePreference):Record<string,unknown>{
  if(!validSourceId(id))throw Error("Invalid source identity.");
  if(patch.interval!==undefined&&!updateCheckIntervals.includes(patch.interval)||patch.notify!==undefined&&typeof patch.notify!=="boolean"||patch.prefetch!==undefined&&typeof patch.prefetch!=="boolean")throw Error("Invalid update check preference.");
  const record=(value:unknown):value is Record<string,unknown>=>!!value&&typeof value==="object"&&!Array.isArray(value);
  const checks=record(input)?input:{};
  const apps=record(checks.apps)?checks.apps:{};
  const value={...appUpdatePreference(Object.hasOwn(apps,id)?apps[id]:undefined),...patch};
  return {...checks,apps:{...apps,[id]:value}};
}
export function scheduledSourceDue(source: TrackedSource, pref: AppUpdatePreference, global: UpdateCheckInterval, lastAttempt: unknown, now: number): boolean {
  const previous = typeof lastAttempt === "number" && Number.isFinite(lastAttempt) && lastAttempt>0 ? lastAttempt : undefined;
  return !isIgnored(source,new Date(now))&&isUpdateCheckDue(pref.interval ?? global,previous,now);
}
export function newNotificationOffers(updates: TrackedSource[], previous: Record<string,string>): TrackedSource[] {
  const prior=previous&&typeof previous==="object"&&!Array.isArray(previous)?previous:{};
  const counts=new Map<string,number>();
  for(const source of updates)counts.set(source.id,(counts.get(source.id)??0)+1);
  return updates.filter(source=>{
    const tag=source.releaseTag===undefined?source.version:source.releaseTag;
    return validSourceId(source.id)&&counts.get(source.id)===1&&validVersionIdentity(tag)&&
      (!Object.hasOwn(prior,source.id)||prior[source.id]!==tag);
  });
}

export function needsVerifiedPrefetch(source: TrackedSource): boolean {
  if(!validSourceId(source.id)||source.packageIdentity!==undefined||source.trackingOnly!==undefined&&source.trackingOnly!==false||!lifecycleAllowed(source)||isIgnored(source))return false;
  if(!automaticDigest(source.sha256)||typeof source.assetUrl!=="string"||!source.assetUrl||source.releaseCheckSucceeded!==true||source.verificationStatus==="failed"||source.hashVerified!==undefined&&typeof source.hashVerified!=="boolean"||source.hashVerified===false)return false;
  const digest=source.sha256.toLowerCase();
  return !(source.downloadPath&&source.hashVerified===true&&automaticDigest(source.downloadedSha256)&&source.downloadedSha256.toLowerCase()===digest);
}


export {mergeScheduleRecords,freshScheduledObservation,freshScheduledComparison,sameNotificationOffer} from "./scheduleRecords.ts";
