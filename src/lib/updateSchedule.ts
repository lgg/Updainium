import {lifecycleAllowed} from "./trackedAuthority.ts";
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


export {mergeScheduleRecords,freshScheduledObservation,freshScheduledComparison,sameNotificationOffer} from "./scheduleRecords.ts";
