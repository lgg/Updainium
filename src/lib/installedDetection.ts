import type { TrackedSource } from "./catalog.ts";
import {boundedObservation,ObservationTimeout} from "./boundedObservation.ts";
import { resolveInstalledVersion, versionsEqual, validVersionIdentity } from "./versionComparison.ts";

export type InstalledVersionOrigin = "detected" | "manual" | "upToDate" | "unknown";

export function getInstalledVersion(
  source: TrackedSource,
  detected: string | null | undefined,
): string | null {
  return resolveInstalledVersion(source, detected);
}

export function applyDetectedVersion(source: TrackedSource, version: string | null | undefined): TrackedSource {
  if (!validVersionIdentity(version)) return source;
  const normalized = version.trim();
  if (source.installedVersionSource === "manual") return source;
  return {
    ...source,
    lastKnownInstalledVersion: normalized,
    installedVersionSource: "detected",
  };
}

export function applyManualVersion(source: TrackedSource, version: string): TrackedSource {
  if (!validVersionIdentity(version)) return source;
  const normalized = version.trim();
  return {
    ...source,
    lastKnownInstalledVersion: normalized,
    installedVersionSource: "manual",
  };
}

export function clearInstalledVersion(source: TrackedSource): TrackedSource {
  const { lastKnownInstalledVersion: _l, installedVersionSource: _s, ...rest } = source;
  return rest as TrackedSource;
}

export function markUpToDate(source: TrackedSource): TrackedSource {
  if (!validVersionIdentity(source.version) || source.version === "Unversioned release") return source;
  return {
    ...source,
    lastKnownInstalledVersion: source.version,
    installedVersionSource: "manual",
  };
}

export function installedVersionOrigin(
  source: TrackedSource,
  detected: string | null | undefined,
): InstalledVersionOrigin {
  if (source.installedVersionSource === "manual" && source.lastKnownInstalledVersion) return "manual";
  if (typeof detected === "string" && detected.trim()) return "detected";
  if (source.lastKnownInstalledVersion) return "manual";
  if (detected === null) return "unknown";
  return "unknown";
}

export function installedVersionStatus(
  source: TrackedSource,
  detected: string | null | undefined,
): InstalledVersionOrigin {
  const resolved = getInstalledVersion(source, detected);
  if (!resolved) return "unknown";
  if (source.installedVersionSource === "manual") return "manual";
  if (typeof detected === "string" && detected.trim()) return "detected";
  return "manual";
}

const INSTALL_WATCH_ATTEMPTS = 24;
const INSTALL_WATCH_INTERVAL_MS = 2500;

const ASSET_EXTENSION_PATTERN =
  /\.(deb|rpm|appimage|dmg|pkg|msi|exe|zip|7z|tgz|tar\.gz|tar\.xz|tar\.zst|zst|snap|flatpakref)$/i;

const UNHELPFUL_ASSET_TOKENS =
  /^(v?\d+|\d+(?:\.\d+)+|\d*x\d+|x86|x64|x86_64|amd64|arm|arm64|aarch64|i386|i686|linux|windows|macos|darwin|osx|deb|rpm|appimage|dmg|pkg|msi|exe|setup|installer|install|universal|full|portable|stable|release)$/i;

export function appNameCandidates(source: TrackedSource): string[] {
  const candidates: string[] = [];
  const add = (value: string | undefined): void => {
    const name = (value ?? "").trim();
    if (name.length < 2) return;
    if (candidates.some((candidate) => candidate.toLowerCase() === name.toLowerCase())) return;
    candidates.push(name);
  };

  add(source.repo.split("/").at(-1));

  const stem = (source.assetName ?? "").replace(ASSET_EXTENSION_PATTERN, "");
  add(stem);
  for (const token of stem.split(/[^a-z0-9]+/i)) {
    if (token.length < 2 || UNHELPFUL_ASSET_TOKENS.test(token)) continue;
    add(token);
  }
  return candidates;
}

export type InstalledDetectionDependencies = {
  invoke: <T = unknown>(command: string, args?: Record<string, unknown>) => Promise<T>;
};

export type InstallWatchDependencies = InstalledDetectionDependencies & {
  appNames?: string[];
  attempts?: number;
  intervalMs?: number;
  sleep?: (ms: number) => Promise<void>;
  isCancelled?: () => boolean;
  expectedVersion?: string;
  /** Optional absolute watch budget, independent of the number of polls. */
  maxDurationMs?: number;
  maxIntervalMs?: number;
  maxQueryDurationMs?: number;
  now?: () => number;
};

export type InstallWatchResult = {
  source: TrackedSource;
  detected: boolean;
  installedVersion: string | null;
  identifier?: string;
  suggestion?: {identifier:string;version:string};
  attempts: number;
  cancelled: boolean;
  timedOut?: true;
  error?: string;
};

export async function watchForInstalledVersion(
  source: TrackedSource,
  dependencies: InstallWatchDependencies,
): Promise<InstallWatchResult> {
  const attempts = Math.max(1, dependencies.attempts ?? INSTALL_WATCH_ATTEMPTS);
  const intervalMs = Math.max(0, dependencies.intervalMs ?? INSTALL_WATCH_INTERVAL_MS);
  const sleep =
    dependencies.sleep ??
    ((ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms)));
  // Repository-name discovery is a hint, never a new executable binding.
  const appNames = dependencies.appNames ?? [source.repo.split("/").at(-1)??""].filter(name=>name.length>=2);
  const isCancelled = dependencies.isCancelled ?? (() => false);
  const now=dependencies.now??(()=>performance.now());
  const deadline=dependencies.maxDurationMs===undefined?Infinity:now()+Math.max(0,dependencies.maxDurationMs);
  const expired=()=>now()>=deadline;
  const maxInterval=Math.max(intervalMs,dependencies.maxIntervalMs??intervalMs);
  const queryBudget=Math.min(30_000,Math.max(1,dependencies.maxQueryDurationMs??30_000));
  const invoke=<T>(command:string,args:Record<string,unknown>)=>boundedObservation(()=>dependencies.invoke<T>(command,args),Math.min(queryBudget,deadline-now()));
  let lastError:string|undefined;
  const result=(attempts:number,cancelled=false):InstallWatchResult=>({
    source,detected:false,installedVersion:null,identifier:source.appIdentifier,attempts,cancelled,error:lastError,
  });
  const timeout=(attempt:number):InstallWatchResult=>({...result(attempt,isCancelled()),timedOut:true});
  for(let attempt=1;attempt<=attempts;attempt++){
    if(isCancelled())return result(attempt-1,true);
    if(expired())return result(attempt-1);
    if(source.appIdentifier){
      try{
        const version=await invoke<string|null>("get_installed_app_version",{identifier:source.appIdentifier});
        if(isCancelled())return result(attempt,true);
        if(expired())return result(attempt);
        const normalized=(version??"").trim();
        if(version!==null&&!validVersionIdentity(version))throw Error("Installed application returned no usable version.");
        if(normalized&&(!dependencies.expectedVersion||versionsEqual(normalized,dependencies.expectedVersion))){
          return {...result(attempt),source:applyDetectedVersion(source,normalized),detected:true,installedVersion:normalized};
        }
      }catch(error){lastError=error instanceof Error?error.message:String(error);if(error instanceof ObservationTimeout)return timeout(attempt);}
    }else{
      const candidates=new Set<string>();
      for(const appName of appNames.slice(0,8)){
        if(isCancelled())return result(attempt,true);
        if(expired())return result(attempt);
        try{
          const id=await invoke<string|null>("identify_installed_app_identifier",{appName});
          if(id?.trim())candidates.add(id.trim());
        }catch(error){lastError=error instanceof Error?error.message:String(error);if(error instanceof ObservationTimeout)return timeout(attempt);}
      }
      if(isCancelled())return result(attempt,true);
      if(expired())return result(attempt);
      if(candidates.size===1&&dependencies.expectedVersion){
        const identifier=[...candidates][0];
        try{
          const version=(await invoke<string|null>("get_installed_app_version",{identifier}))?.trim();
          if(isCancelled())return result(attempt,true);
          if(expired())return result(attempt);
          if(version&&versionsEqual(version,dependencies.expectedVersion))return {...result(attempt),suggestion:{identifier,version}};
        }catch(error){lastError=error instanceof Error?error.message:String(error);if(error instanceof ObservationTimeout)return timeout(attempt);}
      }
    }
    if(isCancelled())return result(attempt,true);
    if(expired())return result(attempt);
    if(attempt<attempts){
      const delay=Math.min(maxInterval,intervalMs*2**Math.min(16,Math.floor((attempt-1)/2)),deadline-now());
      if(delay>0)await sleep(delay);
    }
  }
  return result(attempts);
}

export type InstalledDetectionResult = {
  source: TrackedSource;
  ok: boolean;
  installedVersion: string | null;
  detected: boolean;
  error?: string;
};

export async function checkInstalledFlow(
  source: TrackedSource,
  dependencies: InstalledDetectionDependencies,
): Promise<InstalledDetectionResult> {
  if (!source.appIdentifier) {
    return { source, ok: true, installedVersion: null, detected: false };
  }
  try {
    const installedVersion = await dependencies.invoke<string | null>("get_installed_app_version", {
      identifier: source.appIdentifier,
    });
    if(installedVersion!==null&&!validVersionIdentity(installedVersion))throw Error("Installed application returned no usable version.");
    const nextSource =
      installedVersion && installedVersion.trim() && source.installedVersionSource !== "manual"
        ? applyDetectedVersion(source, installedVersion)
        : source;
    return { source: nextSource, ok: true, installedVersion: installedVersion ?? null, detected: Boolean(installedVersion?.trim()) };
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    return { source, ok: false, installedVersion: null, detected: false, error: message };
  }
}

export const detectInstalledApp = checkInstalledFlow;
export const detectInstalledApplication = checkInstalledFlow;
export const checkInstalledApp = checkInstalledFlow;

export function confirmedInstallReadback(observed:string|null|undefined,target:string,observedAt:number|undefined,uncertain:boolean):boolean{
  return !uncertain&&typeof observed==="string"&&!!observed.trim()&&typeof observedAt==="number"&&Number.isFinite(observedAt)&&observedAt>0&&versionsEqual(observed,target);
}
