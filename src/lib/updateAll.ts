import {notifyObserver} from "./progressObservers.ts";
import {hasVerifiedCacheEvidence} from "./downloadCache.ts";
import {lifecycleAllowed} from "./trackedAuthority.ts";
import {BatchGate} from "./batchGate.ts";
import {snapshotCatalog} from "./catalogSnapshot.ts";
import type { TrackedSource } from "./catalog.ts";
import { isMajorVersionChange as compareMajorVersion, resolveInstalledVersion, hasTrackedVersionUpdate, isReleaseBlocked, comparableInstalledVersion } from "./versionComparison.ts";
import { isIgnored } from "./updateChannels.ts";
import { t } from "./i18n.ts";
import { createDownloadManager, type DownloadDependencies, type DownloadResult, type DownloadProgress, type DownloadStatus } from "./downloadFlow.ts";

export type UpdateAllStatus =
  | "pending"
  | "downloading"
  | "completed"
  | "failed"
  | "skipped"
  | "cancelled";

export type UpdateAllProgress = {
  total: number;
  completed: number;
  failed: number;
  skipped: number;
  cancelled: number;
  eligible?: number;
  currentId?: string | null;
  current?: string | null;
  statuses?: Record<string, UpdateAllStatus>;
  paused?: boolean;
  skipRequested?:string[];
};

export type UpdateAllItemResult = {
  source: TrackedSource;
  ok: boolean;
  error?: string;
  reconciliationRequired?:boolean;
  cancelled?: boolean;
  skipped?: boolean;
  skipReason?: string;
  major?: boolean;
  installedVersion?: string | null;
};

export type UpdateAllResult = {
  ok: boolean;
  total: number;
  eligible: number;
  completed: number;
  failed: number;
  skipped: number;
  cancelled: number;
  results: UpdateAllItemResult[];
  summary: string;
};

export type UpdateAllDependencies = Partial<Omit<DownloadDependencies,"onProgress"|"onStatusChange"|"now">> & {
  installedVersions?: Record<string, string | null | undefined>;
  confirm?: (majorUpdates: UpdateAllMajorUpdate[]) => boolean | Promise<boolean>;
  confirmMajor?: (majorUpdates: UpdateAllMajorUpdate[]) => boolean | Promise<boolean>;
  requestConfirm?: (majorUpdates: UpdateAllMajorUpdate[]) => boolean | Promise<boolean>;
  isCancelled?: () => boolean;
  cancelled?: boolean;
  signal?: { aborted?: boolean };
  onProgress?: (progress: UpdateAllProgress) => void;
  onTransferProgress?: (progress:DownloadProgress)=>void;
  onTransferStatus?: (id:string,status:DownloadStatus)=>void;
  onUpdateProgress?: (progress: UpdateAllProgress) => void;
  onStatusChange?: (progress: UpdateAllProgress) => void;
  stillEligible?: (source:TrackedSource,reviewedInstalled:string|null)=>boolean;
  now?: () => number | string;
};

export type UpdateAllMajorUpdate = {
  source: TrackedSource;
  id: string;
  name: string;
  repo: string;
  appName: string;
  from: string | null;
  to: string;
  installedVersion: string | null;
  latestVersion: string;
  major: true;
};

export type UpdateAllOptions = {
  installedVersions?: Record<string, string | null | undefined>;
  signal?: { aborted?: boolean };
};

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function appNameFor(source: TrackedSource): string {
  return source.repo.split("/").at(-1) ?? source.repo;
}

export function isVerifiedSource(source: TrackedSource | null | undefined): boolean {
  return hasVerifiedCacheEvidence(source);
}

export const isVerified = isVerifiedSource;
export const isVerifiedApplication = isVerifiedSource;
export const isAppVerified = isVerifiedSource;
export const isReleaseVerified = isVerifiedSource;

export function isMajorVersionChange(
  installedVersion: string | null | undefined,
  latestVersion: string | null | undefined,
): boolean {
  return compareMajorVersion(installedVersion,latestVersion);
}

export const isMajorUpdate = isMajorVersionChange;
export const isMajorVersionUpdate = isMajorVersionChange;
export const hasMajorVersionChange = isMajorVersionChange;

export function resolveInstalledForSource(
  source: TrackedSource,
  installedVersions?: Record<string, string | null | undefined>,
): string | null {
  const detected = installedVersions ? installedVersions[source.id] : undefined;
  if (source.portableDirectory) return detected ?? null;
  return resolveInstalledVersion(source, detected ?? null);
}

export function hasUpdateForSource(
  source: TrackedSource,
  installedVersions?: Record<string, string | null | undefined>,
): boolean {
  const installed = resolveInstalledForSource(source, installedVersions);
  return hasTrackedVersionUpdate(source, installed);
}

export function isEligibleForUpdateAll(
  source: TrackedSource,
  installedVersions?: Record<string, string | null | undefined>,
): boolean {
  if (!source || !lifecycleAllowed(source) || source.packageIdentity || source.trackingOnly || !source.assetUrl || source.releaseCheckSucceeded!==undefined&&source.releaseCheckSucceeded!==true) return false;
  if (source.verificationStatus === "failed" || source.hashVerified === false) return false;
  const hasPublishedPortableHash = Boolean(source.portableDirectory && /^[a-f0-9]{64}$/i.test(source.sha256 ?? ""));
  if (!isVerifiedSource(source) && !hasPublishedPortableHash) return false;
  if (isIgnored(source)) return false;
  if (isReleaseBlocked(source)) return false;
  const installed = resolveInstalledForSource(source, installedVersions);
  if (!installed) return false;
  if (!hasTrackedVersionUpdate(source, installed)) return false;
  if (source.appIdentifier === "com.livrasand.updainium") return false;
  return true;
}

export function getEligibleUpdates(
  sources: TrackedSource[],
  installedVersions?: Record<string, string | null | undefined>,
): TrackedSource[] {
  return (sources ?? []).filter((source) =>
    isEligibleForUpdateAll(source, installedVersions),
  );
}

export const getEligibleUpdateAll = getEligibleUpdates;
export const eligibleUpdates = getEligibleUpdates;
export const selectEligibleUpdates = getEligibleUpdates;

export function getMajorUpdates(
  sources: TrackedSource[],
  installedVersions?: Record<string, string | null | undefined>,
): UpdateAllMajorUpdate[] {
  return getEligibleUpdates(sources, installedVersions)
    .map((source) => {
      const installed = resolveInstalledForSource(source, installedVersions);
      if (!isMajorVersionChange(comparableInstalledVersion(source,installed), source.normalizedVersion ?? source.version)) return null;
      return {
        source,
        id: source.id,
        name: appNameFor(source),
        repo: source.repo,
        appName: appNameFor(source),
        from: installed,
        to: source.version,
        installedVersion: installed,
        latestVersion: source.version,
        major: true as const,
      };
    })
    .filter((item): item is UpdateAllMajorUpdate => item !== null);
}

export function createUpdateAllManager(dependencies: UpdateAllDependencies = {}) {
  const deps: UpdateAllDependencies = { ...dependencies };
  // Batch progress and single-download progress are different contracts.
  const {onProgress:_progress,onStatusChange:_status,onTransferProgress,onTransferStatus,now,...downloadDeps}=deps;
  let activeReview:{id:string;installed:string|null}|undefined;
  const eligibleNow=(source:TrackedSource,installed:string|null):boolean=>{
    try{return !deps.stillEligible||deps.stillEligible(snapshotCatalog([source])[0],installed)===true;}
    catch{return false;}
  };
  const requireCurrentReview=(source:TrackedSource)=>{
    if(!activeReview||activeReview.id!==source.id||!eligibleNow(source,activeReview.installed))throw Error("Reviewed update target changed; refresh and review again.");
  };
  const downloadManager = createDownloadManager({
    ...downloadDeps,
    onProgress:progress=>{if(progress.downloadId===currentId)notifyObserver(onTransferProgress,{...progress});},
    onStatusChange:(id,status)=>{if(id===currentId)notifyObserver(onTransferStatus?s=>onTransferStatus(id,s):undefined,status);},
    installedVersion:source=>activeReview?.id===source.id?activeReview.installed:deps.installedVersion?.(source),
    validateBeforeMutation:async(source,historical)=>{
      requireCurrentReview(source);
      await deps.validateBeforeMutation?.(source,historical);
      requireCurrentReview(source);
    },
    shouldCancel:()=>isCancelledNow(),
    ...(now?{now:()=>{const value=now();return typeof value==="number"&&Number.isFinite(value)?value:Date.now();}}:{}),
  } as DownloadDependencies);
  let cancelled = false;
  let running = false;
  let currentId: string | null = null;
  let gate=new BatchGate();
  let lastProgress:UpdateAllProgress|undefined;
  let runSignal:UpdateAllOptions["signal"];

  function isCancelledNow(): boolean {
    if (cancelled) return true;
    try{if(deps.isCancelled?.())return true;}catch{return true;}
    if (deps.cancelled) return true;
    if (deps.signal?.aborted||runSignal?.aborted) return true;
    return false;
  }

  function emitProgress(progress: UpdateAllProgress): void {
    const snapshot=(value:UpdateAllProgress):UpdateAllProgress=>({...value,statuses:value.statuses?{...value.statuses}:undefined,skipRequested:value.skipRequested?[...value.skipRequested]:undefined});
    lastProgress=snapshot({...progress,paused:gate.isPaused,skipRequested:gate.skippedIds});
    // A synchronous observer may call a queue control, which publishes newer
    // state recursively. Do not send an older event to later observers.
    const published=lastProgress;
    for(const observer of [deps.onProgress,deps.onUpdateProgress,deps.onStatusChange]){
      if(lastProgress!==published)break;
      notifyObserver(observer,snapshot(published));
    }
  }

  async function run(
    sourcesInput: TrackedSource[],
    options: UpdateAllOptions | Record<string, string | null> = {},
  ): Promise<UpdateAllResult> {
    if (running) throw new Error("An update batch is already running.");
    running = true;
    try {
    cancelled = false;
    gate=new BatchGate();lastProgress=undefined;
    let resolvedOptions: UpdateAllOptions = (options as UpdateAllOptions) ?? {};
    const optionValues = Object.values(options ?? {});
    const looksLikeInstalledVersionsMap =
      optionValues.length > 0 &&
      optionValues.every((value) => value === null || typeof value === "string") &&
      !("installedVersions" in (options ?? {})) &&
      !("signal" in (options ?? {}));
    if (looksLikeInstalledVersionsMap) {
      resolvedOptions = {
        installedVersions: options as Record<string, string | null>,
      };
    }
    const installedVersions =
      {...(resolvedOptions.installedVersions ?? deps.installedVersions ?? {})};
    runSignal=resolvedOptions.signal;
    const allSources = snapshotCatalog(sourcesInput ?? []);
    if(new Set(allSources.map(source=>source.id)).size!==allSources.length)throw Error("Duplicate applications in update batch.");

    const eligible = getEligibleUpdates(allSources, installedVersions);
    const majorUpdates = getMajorUpdates(allSources, installedVersions);

    const statuses: Record<string, UpdateAllStatus> = Object.create(null);
    for (const source of allSources) {
      statuses[source.id] = eligible.includes(source) ? "pending" : "skipped";
    }

    let skipped = allSources.length - eligible.length;

    let proceedWithMajor = majorUpdates.length === 0;
    const confirmFn =
      deps.confirmMajor ?? deps.confirm ?? deps.requestConfirm;
    if (majorUpdates.length > 0 && typeof confirmFn === "function") {
      try {
        const result = await confirmFn(majorUpdates.map(item=>({...item,source:snapshotCatalog([item.source])[0]})));
        proceedWithMajor = result === true;
      } catch {
        proceedWithMajor = false;
      }
    }

    const toProcess = proceedWithMajor
      ? eligible
      : eligible.filter(
          (source) => !majorUpdates.some((item) => item.source.id === source.id),
        );

    if (!proceedWithMajor) {
      skipped += majorUpdates.length;
      for (const major of majorUpdates) {
        statuses[major.source.id] = "skipped";
      }
    }

    let completed = 0;
    let failed = 0;
    let cancelledCount = 0;
    const results: UpdateAllItemResult[] = allSources.filter(source=>!toProcess.includes(source)).map(source=>({source,ok:false,skipped:true,major:majorUpdates.some(item=>item.id===source.id),skipReason:t(eligible.includes(source)?"updateAll.queueMajorSkipped":"updateAll.queueIneligible"),installedVersion:resolveInstalledForSource(source,installedVersions)}));

    for (const source of eligible) {
      if (!toProcess.includes(source)) {
        if (statuses[source.id] !== "skipped") {
          statuses[source.id] = "skipped";
          skipped += 1;
        }
      }
    }

    emitProgress({
      total: allSources.length,
      eligible: eligible.length,
      completed,
      failed,
      skipped,
      cancelled: cancelledCount,
      currentId: null,
      statuses: { ...statuses },
    });

    for (const source of toProcess) {
      const decision=await gate.claim(source.id,
        ()=>eligibleNow(source,resolveInstalledForSource(source,installedVersions)),
        ()=>{statuses[source.id]="downloading";currentId=source.id;},
        isCancelledNow);
      if (decision==="cancel"||isCancelledNow()) {
        cancelled = true;
        currentId=null;
        statuses[source.id] = "cancelled";
        cancelledCount += 1;
        results.push({
          source,
          ok: false,
          cancelled: true,
          error: t("updateAll.cancelled"),
          major: majorUpdates.some((item) => item.source.id === source.id),
          installedVersion: resolveInstalledForSource(source, installedVersions),
        });
        continue;
      }

      if(decision==="skip"||decision==="ineligible"){
        statuses[source.id]="skipped";skipped++;
        results.push({source,ok:false,skipped:true,skipReason:t(decision==="skip"?"updateAll.queueSkipped":"operations.notCompleted"),installedVersion:resolveInstalledForSource(source,installedVersions)});
        emitProgress({total:allSources.length,eligible:eligible.length,completed,failed,skipped,cancelled:cancelledCount,currentId:null,statuses:{...statuses}});
        continue;
      }

      emitProgress({
        total: allSources.length,
        eligible: eligible.length,
        completed,
        failed,
        skipped,
        cancelled: cancelledCount,
        currentId: source.id,
        current: source.id,
        statuses: { ...statuses },
      });

      let result: DownloadResult;
      activeReview={id:source.id,installed:resolveInstalledForSource(source,installedVersions)};
      try {
        result = await downloadManager.downloadAndOpen(source);
      } catch (error) {
        const detail = messageOf(error);
        failed += 1;
        statuses[source.id] = "failed";
        results.push({
          source,
          ok: false,
          error: detail,
          major: majorUpdates.some((item) => item.source.id === source.id),
          installedVersion: resolveInstalledForSource(source, installedVersions),
        });
        activeReview=undefined;
        currentId = null;
        emitProgress({
          total: allSources.length,
          eligible: eligible.length,
          completed,
          failed,
          skipped,
          cancelled: cancelledCount,
          currentId: null,
          statuses: { ...statuses },
        });
        continue;
      }

      activeReview=undefined;
      currentId = null;

      if (result.ok) {
        completed += 1;
        statuses[source.id] = "completed";
        results.push({
          source: result.source,
          ok: true,
          major: majorUpdates.some((item) => item.source.id === source.id),
          installedVersion: resolveInstalledForSource(source, installedVersions),
        });
      } else if (
        result.error === t("download.cancelled")&&!result.reconciliationRequired
      ) {
        cancelled = true;
        cancelledCount += 1;
        statuses[source.id] = "cancelled";
        results.push({
          source: result.source,
          ok: false,
          cancelled: true,
          error: result.error ?? t("download.cancelled"),
          major: majorUpdates.some((item) => item.source.id === source.id),
          installedVersion: resolveInstalledForSource(source, installedVersions),
        });
      } else {
        failed += 1;
        statuses[source.id] = "failed";
        results.push({
          source: result.source,
          ok: false,
          error: result.error,
          reconciliationRequired:result.reconciliationRequired,
          major: majorUpdates.some((item) => item.source.id === source.id),
          installedVersion: resolveInstalledForSource(source, installedVersions),
        });
      }

      emitProgress({
        total: allSources.length,
        eligible: eligible.length,
        completed,
        failed,
        skipped,
        cancelled: cancelledCount,
        currentId: null,
        statuses: { ...statuses },
      });

      if (cancelled) break;
    }

    if (cancelled) {
      for (const source of toProcess) {
        if (statuses[source.id] === "pending" || statuses[source.id] === "downloading") {
          statuses[source.id] = "cancelled";
          cancelledCount += 1;
          results.push({
            source,
            ok: false,
            cancelled: true,
            error: t("updateAll.cancelled"),
            major: majorUpdates.some((item) => item.source.id === source.id),
            installedVersion: resolveInstalledForSource(source, installedVersions),
          });
        }
      }
    }

    // A skip may consume the last pending item while paused.
    gate.resume();
    const finalResult: UpdateAllResult = {
      ok: failed === 0 && cancelledCount === 0,
      total: allSources.length,
      eligible: eligible.length,
      completed,
      failed,
      skipped,
      cancelled: cancelledCount,
      results:allSources.map(source=>results.find(item=>item.source.id===source.id)!).filter(Boolean),
      summary: t("updateAll.summary",{portable:results.filter(item=>item.ok&&item.source.portableDirectory).length,opened:results.filter(item=>item.ok&&!item.source.portableDirectory).length,failed,skipped,cancelled:cancelledCount}),
    };

    emitProgress({
      total: allSources.length,
      eligible: eligible.length,
      completed,
      failed,
      skipped,
      cancelled: cancelledCount,
      currentId: null,
      statuses: { ...statuses },
    });

    return finalResult;
    } finally {
      activeReview=undefined;
      currentId = null;
      running = false;
      gate.cancel();lastProgress=undefined;runSignal=undefined;
    }
  }

  function publishControl(){if(lastProgress)emitProgress(lastProgress);}
  function pause():boolean{
    if(!running||!lastProgress||gate.isPaused||!Object.entries(lastProgress.statuses??{}).some(([id,status])=>id!==currentId&&status==="pending")||!gate.pause())return false;
    publishControl();return true;
  }
  function resume():boolean{if(!running||!gate.isPaused)return false;gate.resume();publishControl();return true;}
  function skipPending(id:string):boolean{if(!running||lastProgress?.statuses?.[id]!=="pending"||currentId===id||!gate.skip(id))return false;publishControl();return true;}
  function cancel(): void {
    if(cancelled)return;
    cancelled = true;
    gate.cancel();publishControl();
    if (currentId) {
      void downloadManager.cancel(currentId);
    }
  }

  return {
    run,
    pause,resume,skipPending,
    cancel,
    cancelAll: cancel,
    stop: cancel,
    abort: cancel,
    isCancelled: () => cancelled,
    downloadManager,
    getEligibleUpdates: (sources: TrackedSource[]) =>
      getEligibleUpdates(sources, deps.installedVersions),
    getMajorUpdates: (sources: TrackedSource[]) =>
      getMajorUpdates(sources, deps.installedVersions),
  };
}

export const createSmartUpdateAllManager = createUpdateAllManager;
export const createUpdateManager = createUpdateAllManager;
export const createSmartUpdateManager = createUpdateAllManager;

export async function updateAllFlow(...args: unknown[]): Promise<UpdateAllResult> {
  let sources: TrackedSource[] = [];
  let dependencies: UpdateAllDependencies = {} as UpdateAllDependencies;
  let options: UpdateAllOptions = {};

  const first = args[0];
  if (Array.isArray(first)) {
    sources = first as TrackedSource[];
    const second = args[1];
    if (second && typeof second === "object" && !Array.isArray(second)) {
      const obj = second as Record<string, unknown>;
      if (
        "invoke" in obj ||
        "openPath" in obj ||
        "onProgress" in obj ||
        "confirm" in obj ||
        "confirmMajor" in obj ||
        "requestConfirm" in obj ||
        "installedVersions" in obj
      ) {
        dependencies = obj as UpdateAllDependencies;
        options = (args[2] as UpdateAllOptions) ?? {};
      } else {
        options = { installedVersions: obj as Record<string, string | null>, ...(args[2] as object) };
        dependencies = (args[2] as UpdateAllDependencies) ?? {};
      }
    } else if (typeof second === "function") {
      dependencies = { confirm: second as UpdateAllDependencies["confirm"], ...(args[2] as object) } as UpdateAllDependencies;
      options = (args[2] as UpdateAllOptions) ?? {};
    } else {
      dependencies = (args[2] as UpdateAllDependencies) ?? {};
      options = (args[3] as UpdateAllOptions) ?? {};
    }
  } else if (first && typeof first === "object" && !Array.isArray(first)) {
    const obj = first as Record<string, unknown>;
    sources = (obj.sources ?? obj.apps ?? obj.items ?? []) as TrackedSource[];
    const depsCandidate =
      (obj.dependencies ?? obj.deps ?? obj.managerDeps ?? null) as UpdateAllDependencies | null;
    dependencies = (depsCandidate ?? obj) as UpdateAllDependencies;
    if (dependencies === (obj as UpdateAllDependencies)) {
      const { sources: _s, apps: _a, items: _i, dependencies: _d, deps: _dp, options: _o, installedVersions: _iv, ...rest } =
        obj as Record<string, unknown>;
      dependencies = rest as UpdateAllDependencies;
    }
    options = (obj.options ?? {}) as UpdateAllOptions;
    if (obj.installedVersions) {
      options.installedVersions = obj.installedVersions as Record<string, string | null>;
    }
  }

  if (options.installedVersions) {
    dependencies.installedVersions = {
      ...(dependencies.installedVersions ?? {}),
      ...options.installedVersions,
    };
  }

  const manager = createUpdateAllManager(dependencies);
  return manager.run(sources, options);
}

export const updateAll = updateAllFlow;
export const smartUpdateAll = updateAllFlow;
export const smartUpdate = updateAllFlow;
export const updateAllSmart = updateAllFlow;
export const runUpdateAll = updateAllFlow;
export const performUpdateAll = updateAllFlow;
export const startUpdateAll = updateAllFlow;
export const executeUpdateAll = updateAllFlow;
export const processUpdateAll = updateAllFlow;

export const createUpdateAllFlow = createUpdateAllManager;
export const createUpdateAll = createUpdateAllManager;
export const createSmartUpdate = createUpdateAllManager;
export const createSmartUpdateAll = createUpdateAllManager;
export const createUpdateAllOperation = createUpdateAllManager;
export const UpdateAllManager = createUpdateAllManager;
export const SmartUpdateAllManager = createUpdateAllManager;
export const UpdateAll = createUpdateAllManager;
export const eligible = getEligibleUpdates;
export const getEligible = getEligibleUpdates;
export const getUpdates = getEligibleUpdates;
export const getAvailableUpdates = getEligibleUpdates;
export const getMajorVersionUpdates = getMajorUpdates;
export const getMajorUpdatesList = getMajorUpdates;
export const checkMajorVersion = isMajorVersionChange;
export const isMajor = isMajorVersionChange;
export const verified = isVerifiedSource;

export function planUpdateAll(
  sources: TrackedSource[],
  installedVersions?: Record<string, string | null | undefined>,
) {
  const eligible = getEligibleUpdates(sources, installedVersions);
  const majorUpdates = getMajorUpdates(sources, installedVersions);
  const skipped = (sources ?? []).length - eligible.length;
  return { eligible, majorUpdates, skipped, total: (sources ?? []).length };
}

export const planSmartUpdateAll = planUpdateAll;
export const prepareUpdateAll = planUpdateAll;
