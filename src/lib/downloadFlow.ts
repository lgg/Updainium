import type { TrackedSource } from "./catalog.ts";
import { t } from "./i18n.ts";
import { isReleaseBlocked } from "./versionComparison.ts";
import { operationCoordinator, type OperationKind } from "./operationCoordinator.ts";

export type DownloadProgress = {
  downloadId: string;
  phase: "closing" | "downloading" | "verifying" | "opening" | "paused" | "installing";
  received: number;
  total: number | null;
};

export type DownloadStatus = "idle" | "downloading" | "paused" | "cancelling" | "installing" | "completed" | "error";

export type DownloadState = {
  status: DownloadStatus;
  received: number;
  total: number | null;
  error?: string;
  retryCount: number;
};

export type DownloadDependencies = {
  invoke: <T = unknown>(command: string, args?: Record<string, unknown>) => Promise<T>;
  openPath: (path: string) => Promise<void>;
  onProgress?: (progress: DownloadProgress) => void;
  onStatusChange?: (downloadId: string, status: DownloadStatus) => void;
  saveResumeSession?: (source: TrackedSource, session: {
    wasRunning: boolean;
    targetVersion: string;
    launchPath?: string;
    savedAt: number;
  }) => void;
  deleteResumeSession?: (sourceId: string) => void;
  now?: () => number;
  portableRetention?: () => number;
  installedVersion?: (source:TrackedSource)=>string|null|undefined;
  onOutcome?: (source:TrackedSource,kind:OperationKind,from:string|null|undefined,result:DownloadResult)=>Promise<void>|void;
};

export type DownloadResult = {
  source: TrackedSource;
  ok: boolean;
  error?: string;
};

const MAX_RETRIES = 5;

function backoffDelay(attempt: number): number {
  return Math.min(500 * 2 ** Math.min(attempt, 6), 30_000);
}

function isRetryableError(error: unknown): boolean {
  const message = error instanceof Error ? error.message : String(error);
  return /cancelled|timed out|network|connection|ECONNRESET|ETIMEDOUT|ENETUNREACH|5\d\d/.test(message);
}

function appNameFor(source: TrackedSource): string {
  return source.repo.split("/").at(-1) ?? source.repo;
}

export function createDownloadManager(dependencies: DownloadDependencies) {
  const states = new Map<string, DownloadState>();
  const listeners = new Set<(downloadId: string, status: DownloadStatus) => void>();

  function getState(downloadId: string): DownloadState {
    return (
      states.get(downloadId) ?? {
        status: "idle",
        received: 0,
        total: null,
        retryCount: 0,
      }
    );
  }

  function getAllStates(): Map<string, DownloadState> {
    return new Map(states);
  }

  function setState(downloadId: string, partial: Partial<DownloadState>): void {
    const current = getState(downloadId);
    const next: DownloadState = { ...current, ...partial };
    states.set(downloadId, next);
    if (partial.status) {
      listeners.forEach((listener) => listener(downloadId, next.status));
    }
  }

  function onStatusChange(listener: (downloadId: string, status: DownloadStatus) => void): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
  }

  async function prepareUpdateSession(source: TrackedSource): Promise<{ ok: true; session: { wasRunning: boolean; targetVersion: string; launchPath?: string; savedAt: number } | null } | { ok: false; message: string }> {
    const appName = appNameFor(source);
    const baseSession = {
      wasRunning: false,
      targetVersion: source.version,
      savedAt: (dependencies.now ?? (() => Date.now()))(),
    };
    if (!source.appIdentifier) return { ok: true, session: null };
    try {
      const state = await dependencies.invoke<{
        running: boolean;
        launchPath?: string | null;
        isSelf: boolean;
      }>("get_running_app_state", {
        appName,
        appIdentifier: source.appIdentifier,
      });
      if (state.isSelf) {
        return {
          ok: false,
          message: t("download.selfUpdateManual"),
        };
      }
      if (!state.running) return { ok: true, session: null };
      const exited = await dependencies.invoke<boolean>("quit_running_app", {
        appName,
        appIdentifier: source.appIdentifier,
      });
      if (!exited) {
        return {
          ok: false,
          message: `Could not update ${appName}: it is still running after a graceful close request. Close ${appName} manually and try again.`,
        };
      }
      return {
        ok: true,
        session: { ...baseSession, wasRunning: true, launchPath: state.launchPath ?? undefined },
      };
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      return {
        ok: false,
        message: `Could not check whether ${appName} is running: ${message}`,
      };
    }
  }

  async function downloadAndOpen(source: TrackedSource, options: { downloadOnly?: boolean; stageOnly?: boolean } = {}): Promise<DownloadResult> {
    const from = dependencies.installedVersion?.(source);
    const kind:OperationKind = options.downloadOnly ? "self-update" : from ? "update" : "install";
    let result:DownloadResult;
    try { result=await operationCoordinator.run(source.id,kind,()=>executeDownload(source,options)); }
    catch(error){ result={source,ok:false,error:error instanceof Error?error.message:String(error)}; }
    await dependencies.onOutcome?.(source,kind,from,result);
    return result;
  }

  async function executeDownload(source: TrackedSource, options: { downloadOnly?: boolean; stageOnly?: boolean }): Promise<DownloadResult> {
    if (isReleaseBlocked(source)) return { source, ok: false, error: t("detail.releaseBlocked") };
    if (!source.assetUrl || source.releaseCheckSucceeded === false) {
      return { source, ok: false, error: t("download.noAsset") };
    }
    if (source.verificationStatus === "failed" || (source.sha256 && source.hashVerified === false)) {
      return { source, ok: false, error: "The selected asset failed verification. Refresh and verify it before installing." };
    }
    if (source.portableDirectory && !/\.zip$/i.test(source.assetName)) {
      return { source, ok: false, error: "Portable installation requires a ZIP release." };
    }

    const existing = getState(source.id).status;
    if (["downloading", "paused", "cancelling", "installing"].includes(existing)) {
      return { source, ok: false, error: "An operation for this application is already in progress." };
    }
    setState(source.id, { status: "downloading", received: 0, total: null, retryCount: 0 });

    const now = dependencies.now ?? (() => Date.now());
    const previousDownloadPath = source.downloadPath;
    let working: TrackedSource = {
      ...source,
      error: "",
      downloadPath: undefined,
      downloadedSha256: undefined,
      hashVerified: undefined,
      verificationStatus: source.verificationStatus,
      signatureStatus: source.signatureStatus,
    };
    dependencies.deleteResumeSession?.(source.id);

    if (working.appIdentifier && !working.portableDirectory) {
      try {
        const prepared = await prepareUpdateSession(working);
        if (!prepared.ok) {
          setState(source.id, { status: "error", error: prepared.message });
          return { source: { ...working, error: prepared.message }, ok: false, error: prepared.message };
        }
        if (prepared.session) {
          dependencies.saveResumeSession?.(working, prepared.session);
        }
      } catch (error) {
        const message = error instanceof Error ? error.message : String(error);
        const detail = `Could not check whether ${appNameFor(working)} is running: ${message}`;
        setState(source.id, { status: "error", error: detail });
        return { source: { ...working, error: detail }, ok: false, error: detail };
      }
    }

    dependencies.onProgress?.({
      downloadId: source.id,
      phase: "downloading",
      received: 0,
      total: null,
    });

    let lastError: unknown = null;
    let retryCount = 0;

    while (retryCount <= MAX_RETRIES) {
      const state = getState(source.id);
      if (state.status === "cancelling") {
        setState(source.id, { status: "idle", error: t("download.cancelled") });
        return { source: { ...working, error: t("download.cancelled") }, ok: false, error: t("download.cancelled") };
      }

      while (getState(source.id).status === "paused") {
        await new Promise((resolve) => setTimeout(resolve, 200));
        const updated = getState(source.id);
        if (updated.status === "cancelling") {
          setState(source.id, { status: "idle", error: t("download.cancelled") });
          return { source: { ...working, error: t("download.cancelled") }, ok: false, error: t("download.cancelled") };
        }
        if (updated.status !== "paused") break;
      }

      try {
        const downloaded = await dependencies.invoke<{
          path: string;
          sha256: string;
          verified: boolean;
        }>("download_release_asset_resilient", {
          url: working.assetUrl,
          fileName: working.assetName,
          expectedSha256: working.sha256 ?? null,
          downloadId: working.id,
          maxRetries: MAX_RETRIES,
          sourceId: working.id,
          previousPath: previousDownloadPath ?? null,
        });

        dependencies.onProgress?.({
          downloadId: source.id,
          phase: working.portableDirectory && !options.downloadOnly ? "installing" : "opening",
          received: 0,
          total: null,
        });

        working = {
          ...working,
          downloadPath: downloaded.path,
          downloadedSha256: downloaded.sha256,
          hashVerified: downloaded.verified ? true : working.sha256 ? false : undefined,
          verificationStatus: downloaded.verified
            ? "verified"
            : working.sha256
              ? "failed"
              : "unavailable",
        };

        if (getState(source.id).status === "cancelling") {
          setState(source.id, { status: "idle", error: t("download.cancelled") });
          return { source: working, ok: false, error: t("download.cancelled") };
        }

        if (working.portableDirectory) {
          if (working.sha256 && !downloaded.verified) {
            const message = "The published ZIP checksum could not be verified.";
            setState(source.id, { status: "error", error: message });
            return { source: { ...working, error: message }, ok: false, error: message };
          }
          setState(source.id, { status: "installing" });
          try {
            if (options.downloadOnly) {
              if (!options.stageOnly) await dependencies.openPath(downloaded.path);
            } else await dependencies.invoke("portable_install", {
              directory: working.portableDirectory,
              sourceId: working.id,
              sourceUrl: working.url,
              path: downloaded.path,
              version: working.version,
              sha256: downloaded.sha256,
              executable: working.portableExecutable ?? null,
              ...(dependencies.portableRetention ? { retention: dependencies.portableRetention() } : {}),
            });
          } catch (error) {
            const message = error instanceof Error ? error.message : String(error);
            setState(source.id, { status: "error", error: message });
            return { source: { ...working, error: message }, ok: false, error: message };
          }
        } else {
          setState(source.id,{status:"installing"});
          await dependencies.openPath(downloaded.path);
        }
        const completedState = getState(source.id);
        setState(source.id, { status: "completed", received: completedState.total ?? 0, total: completedState.total });
        return { source: working, ok: true };
      } catch (error) {
        lastError = error;
        const message = error instanceof Error ? error.message : String(error);

        if (getState(source.id).status === "cancelling" || message === t("download.cancelled")) {
          setState(source.id, { status: "idle", error: undefined });
          return { source: { ...working, error: t("download.cancelled") }, ok: false, error: t("download.cancelled") };
        }

        retryCount += 1;
        setState(source.id, { retryCount });

        const verificationFailure = message.match(
          /failed SHA-256 verification\. Expected [a-f0-9]{64}, got ([a-f0-9]{64})\./i,
        );
        if (verificationFailure) {
          working = {
            ...working,
            downloadedSha256: verificationFailure[1],
            hashVerified: false,
            verificationStatus: "failed",
          };
          setState(source.id, { status: "error", error: message });
          return {
            source: { ...working, error: message },
            ok: false,
            error: message,
          };
        }

        if (working.downloadPath || getState(source.id).status === "installing" || !isRetryableError(error) || retryCount > MAX_RETRIES) {
          const downloadedPath = working.downloadPath;
          const detail = downloadedPath
            ? `The installer downloaded, but it could not be opened (${downloadedPath}): ${message}`
            : `Could not download the installer: ${message}`;
          setState(source.id, { status: "error", error: detail });
          return {
            source: { ...working, error: detail },
            ok: false,
            error: detail,
          };
        }

        const delay = backoffDelay(retryCount);
        setState(source.id, { status: "downloading", error: `Retry ${retryCount}/${MAX_RETRIES} after ${Math.round(delay / 1000)}s: ${message}` });
        await new Promise((resolve) => setTimeout(resolve, delay));
      }
    }

    const message = lastError instanceof Error ? lastError.message : String(lastError);
    const detail = `Could not download the installer after ${MAX_RETRIES} attempts: ${message}`;
    setState(source.id, { status: "error", error: detail });
    return { source: { ...working, error: detail }, ok: false, error: detail };
  }

  async function pause(downloadId: string): Promise<void> {
    if (getState(downloadId).status !== "downloading") return;
    setState(downloadId, { status: "paused" });
    try {
      await dependencies.invoke("pause_download", { downloadId });
    } catch {
    }
  }

  async function resume(downloadId: string): Promise<void> {
    if (getState(downloadId).status !== "paused") return;
    setState(downloadId, { status: "downloading" });
    try {
      await dependencies.invoke("resume_download", { downloadId });
    } catch {
    }
  }

  async function cancel(downloadId: string): Promise<void> {
    if (operationCoordinator.cancelQueued(downloadId)) return;
    if (!["downloading", "paused"].includes(getState(downloadId).status)) return;
    setState(downloadId, { status: "cancelling" });
    try {
      await dependencies.invoke("cancel_download", { downloadId });
    } catch {
    }
  }

  return {
    getState,
    getAllStates,
    setState,
    onStatusChange,
    downloadAndOpen,
    pause,
    resume,
    cancel,
  };
}

export async function downloadAndOpenFlow(
  source: TrackedSource,
  dependencies: DownloadDependencies,
): Promise<DownloadResult> {
  const manager = createDownloadManager(dependencies);
  return manager.downloadAndOpen(source);
}
