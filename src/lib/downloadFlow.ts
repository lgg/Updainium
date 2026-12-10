import {lifecycleAllowed} from "./trackedAuthority.ts";
import type { TrackedSource } from "./catalog.ts";
import { privateArgs } from "./privateAccess.ts";
import { t } from "./i18n.ts";
import { isReleaseBlocked } from "./versionComparison.ts";
import { operationCoordinator, type OperationKind } from "./operationCoordinator.ts";
import type { ResumeSession } from "./resumeSessions.ts";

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
  openPath: (path: string, sha256: string, source?:TrackedSource, historical?:boolean) => Promise<void>;
  verifyArtifact?: (source:TrackedSource,path:string,digest:string,historical:boolean)=>Promise<void>;
  validateBeforeMutation?: (source:TrackedSource,historical:boolean)=>Promise<void>;
  confirmManualClose?: (source:TrackedSource,reason:string)=>Promise<boolean>;
  shouldCancel?: (id:string)=>boolean;
  onProgress?: (progress: DownloadProgress) => void;
  onStatusChange?: (downloadId: string, status: DownloadStatus) => void;
  saveResumeSession?: (source: TrackedSource, session: ResumeSession) => void|Promise<void>;
  deleteResumeSession?: (sourceId: string) => void|Promise<void>;
  now?: () => number;
  portableRetention?: () => number;
  portableRetentionBudget?:()=>number;
  installedVersion?: (source:TrackedSource)=>string|null|undefined;
  verifyManagedOutcome?: (source:TrackedSource)=>Promise<boolean>;
  beginMutation?: (source:TrackedSource,kind:OperationKind,from:string|null|undefined)=>Promise<string>;
  onOutcome?: (source:TrackedSource,kind:OperationKind,from:string|null|undefined,result:DownloadResult,attemptId?:string)=>Promise<void>|void;
};

export type DownloadResult = {
  source: TrackedSource;
  ok: boolean;
  error?: string;
  reconciliationRequired?:boolean;
};

const MAX_RETRIES = 5;

function appNameFor(source: TrackedSource): string {
  return source.repo.split("/").at(-1) ?? source.repo;
}

export function createDownloadManager(dependencies: DownloadDependencies) {
  const states = new Map<string, DownloadState>();
  const submitted = new Map<string,symbol>();
  const attempts = new Map<string,{nativeId:string;transferring:boolean}>();
  const controls = new Map<string,Promise<void>>();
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
      for(const listener of listeners){try{listener(downloadId,next.status);}catch(error){console.error("Download status observer failed",error instanceof Error?error.name:"Error");}}
    }
  }

  function onStatusChange(listener: (downloadId: string, status: DownloadStatus) => void): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
  }

  function cancellationRequested(id:string):boolean{return getState(id).status==="cancelling"||dependencies.shouldCancel?.(id)===true;}
  async function waitForControls(id:string):Promise<void>{
    // A queued cancel/resume must be observed before any mutation can start.
    for(;;){
      const pending=controls.get(id);
      if(pending){await pending;continue;}
      if(getState(id).status!=="paused"||cancellationRequested(id))return;
      await new Promise(resolve=>setTimeout(resolve,25));
    }
  }
  function nativeProgressSource(nativeId:string):string|undefined{
    for(const [id,attempt] of attempts)if(attempt.transferring&&attempt.nativeId===nativeId)return id;
  }

  async function prepareUpdateSession(source: TrackedSource,historical:boolean): Promise<{ ok: true; session: ResumeSession | null } | { ok: false; message: string }> {
    const appName = appNameFor(source);
    if (!source.appIdentifier) return { ok: true, session: null };
    const baseSession = {
      sourceUrl:source.url,appIdentifier:source.appIdentifier,
      wasRunning: false,
      targetVersion: source.normalizedVersion ?? source.version,
      savedAt: (dependencies.now ?? (() => Date.now()))(),
    };
    const manualClose=async(reason:string):Promise<{ok:true;session:null}|{ok:false;message:string}>=>{
      await waitForControls(source.id);
      if(cancellationRequested(source.id))return {ok:false,message:t("download.cancelled")};
      if(!dependencies.confirmManualClose)return {ok:false,message:reason};
      setState(source.id,{status:"installing"});
      const confirmed=await dependencies.confirmManualClose(source,reason);
      return confirmed&&!cancellationRequested(source.id)?{ok:true,session:null}:{ok:false,message:t("download.cancelled")};
    };
    let state: {running:boolean;launchPath?:string|null;isSelf:boolean};
    try {
      state = await dependencies.invoke<{
        running: boolean;
        launchPath?: string | null;
        isSelf: boolean;
      }>("get_running_app_state", {
        appName,
        appIdentifier: source.appIdentifier,
      });
    } catch (error) {
      return await manualClose(`Could not check whether ${appName} is running: ${error instanceof Error?error.message:String(error)}`);
    }
    if (state.isSelf) return {ok:false,message:t("download.selfUpdateManual")};
    {
      await waitForControls(source.id);
      if (cancellationRequested(source.id)) return { ok: false, message: t("download.cancelled") };
      if (!state.running) return { ok: true, session: null };
      await dependencies.validateBeforeMutation?.(source,historical);
      await waitForControls(source.id);
      if(cancellationRequested(source.id))return {ok:false,message:t("download.cancelled")};
      // Shutdown is a mutation; do not allow cancellation to race the close request.
      setState(source.id,{status:"installing"});
      dependencies.onProgress?.({downloadId:source.id,phase:"closing",received:0,total:null});
      let exited:boolean;
      try{
        exited=await dependencies.invoke<boolean>("quit_running_app",{
          sourceId:source.id,appName,appIdentifier:source.appIdentifier,
        });
      }catch(error){
        return await manualClose(`Could not close ${appName}: ${error instanceof Error?error.message:String(error)}`);
      }
      if (!exited) {
        return await manualClose(`Could not update ${appName}: it is still running after a graceful close request.`);
      }
      return {
        ok: true,
        session: { ...baseSession, wasRunning: true, launchPath: state.launchPath ?? undefined },
      };
    }
  }

  async function downloadAndOpen(source: TrackedSource, options: { downloadOnly?: boolean; stageOnly?: boolean; repair?:boolean; historical?:boolean; automaticFrom?:string } = {}): Promise<DownloadResult> {
    if (submitted.has(source.id)) return {source,ok:false,error:"An operation for this application is already queued or running."};
    const owner=Symbol(source.id);
    submitted.set(source.id,owner);
    try {
      const from = dependencies.installedVersion?.(source);
      const kind:OperationKind = options.downloadOnly ? "self-update" : from ? "update" : "install";
      return await operationCoordinator.run(source.id,kind,async()=>{
        let attemptId:string|undefined;
        const attempt={nativeId:crypto.randomUUID(),transferring:false};
        attempts.set(source.id,attempt);
        let result:DownloadResult;
        try{
          result=await executeDownload(source,options,async()=>{
            if(dependencies.beginMutation)attemptId=await dependencies.beginMutation(source,kind,from);
          },attempt);
        }catch(error){
          // An unexpected observer/preflight failure must not strand the UI as busy.
          const detail=error instanceof Error?error.message:String(error);
          if(["downloading","paused","cancelling","installing"].includes(getState(source.id).status))setState(source.id,{status:"error",error:detail});
          result={source,ok:false,error:detail,reconciliationRequired:attemptId!==undefined};
        }finally{
          // Late native responses are scoped to this unique transfer, never a later run.
          attempts.delete(source.id);
          controls.delete(source.id);
        }
        // Keep the application operation reserved until its outcome is recorded.
        try { await dependencies.onOutcome?.(source,kind,from,result,attemptId); }
        catch(error) { console.error("Could not record operation outcome",error instanceof Error?error.name:"Error"); }
        return result;
      },owner);
    } catch(error) { return {source,ok:false,error:cancellationRequested(source.id)||error instanceof Error&&error.message==="Operation cancelled before execution."?t("download.cancelled"):error instanceof Error?error.message:String(error)}; }
    finally { submitted.delete(source.id); }
  }

  async function executeDownload(source: TrackedSource, options: { downloadOnly?: boolean; stageOnly?: boolean; repair?:boolean; historical?:boolean; automaticFrom?:string },beginMutation:()=>Promise<void>,attempt:{nativeId:string;transferring:boolean}): Promise<DownloadResult> {
    if(dependencies.shouldCancel?.(source.id))return {source,ok:false,error:t("download.cancelled")};
    if(!lifecycleAllowed(source))return {source,ok:false,error:"Application updates are delegated; review its update authority first."};
    if(options.automaticFrom&&(!source.portableDirectory||source.trackingOnly||source.appIdentifier||source.packageIdentity||options.downloadOnly||options.repair||options.historical))return {source,ok:false,error:"Automatic update requires an existing managed portable installation."};
    if (isReleaseBlocked(source)) return { source, ok: false, error: t("detail.releaseBlocked") };
    if (!source.assetUrl || source.releaseCheckSucceeded === false) {
      return { source, ok: false, error: t("download.noAsset") };
    }
    if (source.verificationStatus === "failed" || (source.sha256 && source.hashVerified === false)) {
      return { source, ok: false, error: "The selected asset failed verification. Refresh and verify it before installing." };
    }
    if(options.repair&&(!source.portableDirectory||!source.sha256||dependencies.installedVersion?.(source)!==source.version))return {source,ok:false,error:"Repair requires a published checksum and the exact installed managed version."};
    if (source.portableDirectory) {
      const standalone=source.assetExtension?.toLowerCase()===".exe";
      const safeStandalone=standalone&&/\.exe$/i.test(source.assetName)&&!!source.portableExecutable?.trim()&&!/(?:^|[^a-z0-9])(?:setup|installer|uninstaller|unins[0-9]*)(?:$|[^a-z0-9])/i.test(source.assetName);
      if(standalone?!safeStandalone:!/\.(zip|appimage|tar\.gz|dmg)$/i.test(source.assetName)){
        return {source,ok:false,error:"Managed installation requires a supported archive or an explicitly selected standalone Windows EXE."};
      }
    }

    const existing = getState(source.id).status;
    if (["downloading", "paused", "cancelling", "installing"].includes(existing)) {
      return { source, ok: false, error: "An operation for this application is already in progress." };
    }
    setState(source.id, { status: "downloading", received: 0, total: null, retryCount: 0, error: undefined });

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
    try{
      await dependencies.deleteResumeSession?.(source.id);
      await dependencies.validateBeforeMutation?.(source,options.historical===true);
    }catch(error){
      const detail=error instanceof Error?error.message:String(error);
      setState(source.id,{status:"error",error:detail});
      return {source,ok:false,error:detail};
    }
    let resumeAttempted=false;
    let directMutationEntered=false;
    dependencies.onProgress?.({
      downloadId: source.id,
      phase: "downloading",
      received: 0,
      total: null,
    });

    // The native downloader owns the only retry budget. Never repeat an installer invocation.
    {
      if (cancellationRequested(source.id)) {
        setState(source.id, { status: "idle", error: t("download.cancelled") });
        return { source: { ...working, error: t("download.cancelled") }, ok: false, error: t("download.cancelled") };
      }

      await waitForControls(source.id);

      try {
        if(cancellationRequested(source.id))throw Error(t("download.cancelled"));
        attempt.transferring=true;
        const downloaded = await dependencies.invoke<{
          path: string;
          sha256: string;
          verified: boolean;
        }>("download_release_asset_resilient", {
          url: working.assetUrl,
          ...privateArgs(working),
          fileName: working.assetName,
          expectedSha256: working.sha256 ?? null,
          downloadId: attempt.nativeId,
          maxRetries: MAX_RETRIES,
          sourceId: working.id,
          previousPath: options.historical?null:previousDownloadPath ?? null,
          reviewedVersion:working.version,
          ...(options.historical?{historical:true}:{}),
          ...(options.automaticFrom?{automaticFrom:options.automaticFrom}:{}),
        }).finally(()=>{attempt.transferring=false;});
        await waitForControls(source.id);

        dependencies.onProgress?.({
          downloadId: source.id,
          phase: dependencies.verifyArtifact && !working.trackingOnly && !(options.downloadOnly&&options.stageOnly) ? "verifying" : working.portableDirectory && !options.downloadOnly ? "installing" : "opening",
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

        if (cancellationRequested(source.id)) {
          setState(source.id, { status: "idle", error: t("download.cancelled") });
          return { source: working, ok: false, error: t("download.cancelled") };
        }

        if (!/^[a-f0-9]{64}$/i.test(downloaded.sha256) || (working.sha256 && (!downloaded.verified || downloaded.sha256.toLowerCase() !== working.sha256.replace(/^sha256:/i, "").toLowerCase()))) {
          const message = "The published checksum could not be verified.";
          setState(source.id, { status: "error", error: message });
          return { source: { ...working, hashVerified:false, verificationStatus:"failed", error: message }, ok: false, error: message };
        }
        await waitForControls(source.id);
        if (cancellationRequested(source.id)) {
          setState(source.id,{status:"idle",error:t("download.cancelled")});
          return {source:working,ok:false,error:t("download.cancelled")};
        }
        // Verify the exact downloaded artifact before requesting a graceful shutdown.
        if(!working.trackingOnly && !(options.downloadOnly&&options.stageOnly)){
          await dependencies.verifyArtifact?.(working,downloaded.path,downloaded.sha256,options.historical===true);
        }
        await waitForControls(source.id);
        if(cancellationRequested(source.id)){
          setState(source.id,{status:"idle",error:t("download.cancelled")});
          return {source:working,ok:false,error:t("download.cancelled")};
        }
        await dependencies.validateBeforeMutation?.(working,options.historical===true);
        await waitForControls(source.id);
        if(cancellationRequested(source.id))throw Error(t("download.cancelled"));
        if (!options.downloadOnly && working.appIdentifier && !working.portableDirectory && !working.trackingOnly) {
          try {
            const prepared = await prepareUpdateSession(working,options.historical===true);
            if (!prepared.ok) {
              setState(source.id, { status: prepared.message === t("download.cancelled") ? "idle" : "error", error: prepared.message });
              return { source: { ...working, error: prepared.message }, ok: false, error: prepared.message };
            }
            if (prepared.session&&dependencies.saveResumeSession) {
              resumeAttempted=true;
              await dependencies.saveResumeSession(working, prepared.session);
            }
          } catch (error) {
            const message = error instanceof Error ? error.message : String(error);
            throw Error(`Could not prepare ${appNameFor(working)} for update: ${message}`);
          }
        }
    
        await dependencies.validateBeforeMutation?.(working,options.historical===true);
        await waitForControls(source.id);
        if(cancellationRequested(source.id))throw Error(t("download.cancelled"));
        if(dependencies.verifyArtifact){dependencies.onProgress?.({downloadId:source.id,phase:working.portableDirectory&&!options.downloadOnly?"installing":"opening",received:0,total:null});}
        // A progress subscriber can request cancellation synchronously. Check
        // again before entering an irreversible native operation.
        await waitForControls(source.id);
        if(cancellationRequested(source.id))throw Error(t("download.cancelled"));
        if(!options.downloadOnly&&!working.trackingOnly){
          // A crash after this durable write cannot lose the uncertainty marker.
          await beginMutation();
          await dependencies.validateBeforeMutation?.(working,options.historical===true);
          await waitForControls(source.id);
          if(cancellationRequested(source.id))throw Error(t("download.cancelled"));
        }
        if (working.portableDirectory) {
          setState(source.id, { status: "installing" });
          try {
            if (!options.downloadOnly) {
              const result=await dependencies.invoke<{version?:string|null;executable?:string|null}>("portable_install", {
                assetName:working.assetName,
                assetUrl:working.assetUrl,
                expectedSha256:working.sha256??null,
                historical:options.historical===true,
              directory: working.portableDirectory,
              sourceId: working.id,
              sourceUrl: working.url,
              path: downloaded.path,
              version: working.version,
              sha256: downloaded.sha256,
              executable: working.portableExecutable ?? null,
              ...(options.repair ? {repair:true} : {}),
              ...(options.automaticFrom ? {automaticFrom:options.automaticFrom} : {}),
              ...(dependencies.portableRetention ? { retention: dependencies.portableRetention() } : {}),
              ...(dependencies.portableRetentionBudget?{retentionBudgetGib:dependencies.portableRetentionBudget()}:{}),
            });
              if(!result||result.version!==working.version||!result.executable||dependencies.verifyManagedOutcome&&!(await dependencies.verifyManagedOutcome(working))){
                const error="Managed installation result requires reconciliation.";
                setState(source.id,{status:"error",error});return {source:working,ok:false,error,reconciliationRequired:true};
              }
            }
          } catch (error) {
            const message = error instanceof Error ? error.message : String(error);
            setState(source.id, { status: "error", error: message });
            return { source: { ...working, error: message }, ok: false, error: message,reconciliationRequired:!options.downloadOnly };
          }
        } else if(!working.trackingOnly&&!options.downloadOnly) {
          setState(source.id,{status:"installing"});
          directMutationEntered=true;
          await dependencies.openPath(downloaded.path, downloaded.sha256,working,options.historical===true);
        }
        const completedState = getState(source.id);
        setState(source.id, { status: "completed", received: completedState.total ?? 0, total: completedState.total });
        return { source: working, ok: true };
      } catch (error) {
        let message = error instanceof Error ? error.message : String(error);
        if(resumeAttempted){
          try{await dependencies.deleteResumeSession?.(source.id);}
          catch(revokeError){message += "; Could not revoke restart consent: "+(revokeError instanceof Error?revokeError.message:String(revokeError));}
        }

        // Once installer IPC has started, even cancellation-shaped or checksum-shaped
        // errors cannot prove that the external installer made no changes.
        if (directMutationEntered) {
          const detail = `The installer downloaded, but its launch outcome could not be confirmed: ${message}`;
          setState(source.id, { status: "error", error: detail });
          return { source: { ...working, error: detail }, ok: false, error: detail, reconciliationRequired: true };
        }

        if (message === t("download.cancelled") || getState(source.id).status !== "installing" && cancellationRequested(source.id)) {
          setState(source.id, { status: "idle", error: undefined });
          return { source: { ...working, error: t("download.cancelled") }, ok: false, error: t("download.cancelled") };
        }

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

        const detail = working.downloadPath
          ? `The installer downloaded, but it could not be opened: ${message}`
          : `Could not download the installer: ${message}`;
        setState(source.id, { status: "error", error: detail });
        return { source: { ...working, error: detail }, ok: false, error: detail };
      }
    }
  }

  function control(downloadId:string,action:"pause"|"resume"|"cancel"):Promise<void>{
    const attempt=attempts.get(downloadId);
    const previousTail=controls.get(downloadId);
    const current=()=>attempts.get(downloadId)===attempt;
    const run=async()=>{
      if(!current())return;
      const previous=getState(downloadId).status;
      if(action==="pause"?previous!=="downloading":action==="resume"?previous!=="paused":previous!=="downloading"&&previous!=="paused")return;
      const next=action==="pause"?"paused":action==="resume"?"downloading":"cancelling";
      setState(downloadId,{status:next,error:undefined});
      try{
        // During frontend-only preparation/verification the local gate is sufficient.
        // During transfer, wait for the exact native registration if IPC overtook it.
        if(!attempt){await dependencies.invoke(action+"_download",{downloadId});return;}
        for(let retry=0;attempt.transferring&&current();retry++){
          const accepted=await dependencies.invoke<boolean>(action+"_download",{downloadId:attempt.nativeId});
          if(accepted!==false||!attempt.transferring||!current())return;
          if(retry>=39)throw Error("Native download control was not registered; retry the action.");
          await new Promise(resolve=>setTimeout(resolve,25));
        }
      }catch(error){
        if(current()&&getState(downloadId).status===next)setState(downloadId,{status:previous,error:error instanceof Error?error.message:String(error)});
      }
    };
    // Install the tail before running callbacks: reentrant controls also queue.
    const task=(previousTail??Promise.resolve()).then(run);
    const tail=task.finally(()=>{if(controls.get(downloadId)===tail)controls.delete(downloadId);});
    controls.set(downloadId,tail);
    return tail;
  }
  function pause(downloadId:string):Promise<void>{return control(downloadId,"pause");}
  function resume(downloadId:string):Promise<void>{return control(downloadId,"resume");}
  async function cancel(downloadId:string):Promise<void>{
    const owner=submitted.get(downloadId);
    if(owner&&operationCoordinator.cancelQueued(downloadId,owner))return;
    await control(downloadId,"cancel");
  }

  return {
    getState,
    getAllStates,
    nativeProgressSource,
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
