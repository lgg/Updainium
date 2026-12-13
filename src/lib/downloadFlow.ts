import {notifyObserver} from "./progressObservers.ts";
import {snapshotCatalog} from "./catalogSnapshot.ts";
import {lifecycleAllowed} from "./trackedAuthority.ts";
import type { TrackedSource } from "./catalog.ts";
import { privateArgs } from "./privateAccess.ts";
import { t } from "./i18n.ts";
import { isReleaseBlocked } from "./versionComparison.ts";
import { operationCoordinator, type OperationKind } from "./operationCoordinator.ts";
import type { ResumeSession } from "./resumeSessions.ts";
import {TransferControls,type TransferAttempt,type TransferStatus,type NativeTransferState} from "./transferControls.ts";
import {downloadedCache,downloadVerificationFailure} from "./downloadCache.ts";

export type DownloadProgress = {
  downloadId: string;
  phase: "closing" | "downloading" | "verifying" | "opening" | "paused" | "installing";
  received: number;
  total: number | null;
};

export type DownloadStatus = TransferStatus;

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
  beginMutation?: (source:TrackedSource,kind:OperationKind,from:string|null|undefined,automaticFrom?:string)=>Promise<string>;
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
  const controls=new TransferControls({
    status:id=>getState(id).status,
    update:(id,status,error)=>setState(id,{status,error}),
    invoke:(action,nativeId,sequence)=>dependencies.invoke<boolean>(action+"_download",{downloadId:nativeId,sequence}),
    observe:(nativeId,sequence)=>dependencies.invoke<NativeTransferState>("download_control_state",{downloadId:nativeId,sequence}),
    cancelled:id=>cancellationRequested(id),
  });
  const listeners = new Set<(downloadId: string, status: DownloadStatus) => void>();

  function getState(downloadId: string): DownloadState {
    return (
      {...(states.get(downloadId) ?? {
        status: "idle",
        received: 0,
        total: null,
        retryCount: 0,
      })}
    );
  }

  function getAllStates(): Map<string, DownloadState> {
    return new Map([...states].map(([id,state])=>[id,{...state}]));
  }

  function setState(downloadId: string, partial: Partial<DownloadState>): void {
    const current = getState(downloadId);
    const next: DownloadState = { ...current, ...partial };
    states.set(downloadId, next);
    if (partial.status) {
      notifyObserver(dependencies.onStatusChange?status=>dependencies.onStatusChange?.(downloadId,status):undefined,next.status);
      for(const listener of [...listeners]){
        if(states.get(downloadId)?.status!==next.status)break;
        notifyObserver(status=>listener(downloadId,status),next.status);
      }
    }
  }

  function onStatusChange(listener: (downloadId: string, status: DownloadStatus) => void): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
  }

  function cancellationRequested(id:string):boolean{
    if(getState(id).status==="cancelling")return true;
    try{return dependencies.shouldCancel?.(id)===true;}catch{return true;}
  }
  const waitForControls=(id:string)=>controls.wait(id);
  const nativeProgressSource=(nativeId:string)=>controls.sourceFor(nativeId);
  function acceptNativeProgress(progress:DownloadProgress):string|undefined{
    const id=nativeProgressSource(progress.downloadId);
    if(!id||!["downloading","paused","cancelling","control-unknown"].includes(getState(id).status)||
       !["downloading","verifying","paused"].includes(progress.phase)||
       !Number.isSafeInteger(progress.received)||progress.received<0||
       progress.total!==null&&(!Number.isSafeInteger(progress.total)||progress.total<progress.received))return;
    setState(id,{received:progress.received,total:progress.total});
    notifyObserver(dependencies.onProgress,{...progress,downloadId:id});
    return id;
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
      if(!await controls.seal(source.id))return {ok:false,message:t("download.cancelled")};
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
    if (!state || typeof state.running !== "boolean" || typeof state.isSelf !== "boolean" ||
      (state.launchPath != null && (typeof state.launchPath !== "string" || !state.launchPath.trim() || /[\u0000-\u001f]/.test(state.launchPath)))) {
      return await manualClose(`Could not check whether ${appName} is running: invalid native process evidence.`);
    }
    if (state.isSelf) return {ok:false,message:t("download.selfUpdateManual")};
    {
      await waitForControls(source.id);
      if (cancellationRequested(source.id)) return { ok: false, message: t("download.cancelled") };
      if (!state.running) return { ok: true, session: null };
      await dependencies.validateBeforeMutation?.(source,historical);
      await waitForControls(source.id);
      if(cancellationRequested(source.id))return {ok:false,message:t("download.cancelled")};
      // Shutdown is a mutation; seal controls before entering the close request.
      if(!await controls.seal(source.id))return {ok:false,message:t("download.cancelled")};
      notifyObserver(dependencies.onProgress,{downloadId:source.id,phase:"closing",received:0,total:null});
      let exited:boolean;
      try{
        exited=await dependencies.invoke<boolean>("quit_running_app",{
          sourceId:source.id,appName,appIdentifier:source.appIdentifier,
        });
      }catch(error){
        return await manualClose(`Could not close ${appName}: ${error instanceof Error?error.message:String(error)}`);
      }
      if (exited !== true) {
        return await manualClose(`Could not update ${appName}: it is still running after a graceful close request.`);
      }
      return {
        ok: true,
        session: { ...baseSession, wasRunning: true, launchPath: state.launchPath ?? undefined },
      };
    }
  }

  async function downloadAndOpen(input: TrackedSource, requestedOptions: { downloadOnly?: boolean; stageOnly?: boolean; repair?:boolean; historical?:boolean; automaticFrom?:string } = {}): Promise<DownloadResult> {
    // The operation may wait behind another application. Preserve the exact
    // reviewed identity, asset, policy and options instead of a live UI object.
    let source:TrackedSource;
    try{source=snapshotCatalog([input])[0];}
    catch{return {source:input,ok:false,error:"The reviewed download source could not be captured."};}
    const options={...requestedOptions};
    if (submitted.has(source.id)) return {source,ok:false,error:"An operation for this application is already queued or running."};
    const owner=Symbol(source.id);
    submitted.set(source.id,owner);
    try {
      const from = dependencies.installedVersion?.(source);
      const kind:OperationKind = options.downloadOnly ? "self-update" : from ? "update" : "install";
      return await operationCoordinator.run(source.id,kind,async()=>{
        let attemptId:string|undefined;
        const attempt=controls.begin(source.id,crypto.randomUUID());
        let result:DownloadResult;
        try{
          result=await executeDownload(source,options,async()=>{
            if(dependencies.beginMutation)attemptId=await dependencies.beginMutation(source,kind,from,options.automaticFrom);
            if(options.automaticFrom&&!attemptId)throw Error("Automatic update requires a durable operation claim.");
            return attemptId;
          },attempt);
        }catch(error){
          // An unexpected observer/preflight failure must not strand the UI as busy.
          const detail=error instanceof Error?error.message:String(error);
          if(["downloading","paused","cancelling","control-unknown","installing"].includes(getState(source.id).status))setState(source.id,{status:"error",error:detail});
          result={source,ok:false,error:detail,reconciliationRequired:attemptId!==undefined};
        }finally{
          // Late native responses are scoped to this unique transfer, never a later run.
          controls.finish(source.id,attempt);
        }
        // Keep the application operation reserved until its outcome is recorded.
        try { await dependencies.onOutcome?.(source,kind,from,result,attemptId); }
        catch {
          const error="Operation outcome could not be saved. Review the installed state before retrying.";
          result={...result,ok:false,error,reconciliationRequired:attemptId!==undefined||result.reconciliationRequired===true};
          setState(source.id,{status:"error",error});
        }
        return result;
      },owner);
    } catch(error) { return {source,ok:false,error:cancellationRequested(source.id)||error instanceof Error&&error.message==="Operation cancelled before execution."?t("download.cancelled"):error instanceof Error?error.message:String(error)}; }
    finally { submitted.delete(source.id); }
  }

  async function executeDownload(source: TrackedSource, options: { downloadOnly?: boolean; stageOnly?: boolean; repair?:boolean; historical?:boolean; automaticFrom?:string },beginMutation:()=>Promise<string|undefined>,attempt:TransferAttempt): Promise<DownloadResult> {
    if(cancellationRequested(source.id))return {source,ok:false,error:t("download.cancelled")};
    if(!lifecycleAllowed(source))return {source,ok:false,error:"Application updates are delegated; review its update authority first."};
    if(options.automaticFrom&&(!source.portableDirectory||source.trackingOnly||source.appIdentifier||source.packageIdentity||options.downloadOnly||options.repair||options.historical))return {source,ok:false,error:"Automatic update requires an existing managed portable installation."};
    if (isReleaseBlocked(source)) return { source, ok: false, error: t("detail.releaseBlocked") };
    if (!source.assetUrl || source.releaseCheckSucceeded!==undefined&&source.releaseCheckSucceeded!==true) {
      return { source, ok: false, error: t("download.noAsset") };
    }
    if (source.verificationStatus === "failed" || source.hashVerified === false) {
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
    if (["downloading", "paused", "cancelling", "control-unknown", "installing"].includes(existing)) {
      return { source, ok: false, error: "An operation for this application is already in progress." };
    }
    setState(source.id, { status: "downloading", received: 0, total: null, retryCount: 0, error: undefined });

    const previousDownloadPath = source.downloadPath;
    // Keep an earlier completed cache binding until we have new exact
    // evidence. A failed network attempt does not invalidate the old file.
    let working:TrackedSource={...source,error:""};
    let downloadedThisAttempt=false;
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
    notifyObserver(dependencies.onProgress,{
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
        }).finally(()=>controls.endTransfer(source.id,attempt));
        await waitForControls(source.id);

        const evidence=downloadedCache(working,downloaded);
        working={...working,...evidence.fields};
        if(!evidence.ok){
          const message="The published checksum or downloaded file evidence could not be verified.";
          setState(source.id,{status:"error",error:message});
          return {source:{...working,error:message},ok:false,error:message};
        }
        downloadedThisAttempt=true;
        if(cancellationRequested(source.id)){
          setState(source.id,{status:"idle",error:t("download.cancelled")});
          return {source:working,ok:false,error:t("download.cancelled")};
        }
        notifyObserver(dependencies.onProgress,{
          downloadId: source.id,
          phase: dependencies.verifyArtifact && !working.trackingOnly && !(options.downloadOnly&&options.stageOnly) ? "verifying" : working.portableDirectory && !options.downloadOnly ? "installing" : "opening",
          received: 0,
          total: null,
        });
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
        if(dependencies.verifyArtifact){notifyObserver(dependencies.onProgress,{downloadId:source.id,phase:working.portableDirectory&&!options.downloadOnly?"installing":"opening",received:0,total:null});}
        // A progress subscriber can request cancellation synchronously. Check
        // again before entering an irreversible native operation.
        await waitForControls(source.id);
        if(cancellationRequested(source.id))throw Error(t("download.cancelled"));
        let mutationAttempt:string|undefined;
        if(!options.downloadOnly&&!working.trackingOnly){
          // A crash after this durable write cannot lose the uncertainty marker.
          mutationAttempt=await beginMutation();
          await dependencies.validateBeforeMutation?.(working,options.historical===true);
          await waitForControls(source.id);
          if(cancellationRequested(source.id))throw Error(t("download.cancelled"));
        }
        if(!await controls.seal(source.id))throw Error(t("download.cancelled"));
        if (working.portableDirectory) {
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
              ...(options.automaticFrom ? {automaticFrom:options.automaticFrom,automaticAttempt:mutationAttempt} : {}),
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
          directMutationEntered=true;
          await dependencies.openPath(downloaded.path, downloaded.sha256,working,options.historical===true);
        }
        const completedState = getState(source.id);
        setState(source.id, { status: "completed", received: completedState.total ?? completedState.received, total: completedState.total });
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

        const verificationFailure=downloadVerificationFailure(message);
        if (verificationFailure) {
          working={...working,...verificationFailure};
          setState(source.id, { status: "error", error: message });
          return {
            source: { ...working, error: message },
            ok: false,
            error: message,
          };
        }

        const detail = downloadedThisAttempt
          ? `The installer downloaded, but it could not be opened: ${message}`
          : `Could not download the installer: ${message}`;
        setState(source.id, { status: "error", error: detail });
        return { source: { ...working, error: detail }, ok: false, error: detail };
      }
    }
  }

  function pause(downloadId:string):Promise<void>{return controls.request(downloadId,"pause");}
  function resume(downloadId:string):Promise<void>{return controls.request(downloadId,"resume");}
  async function cancel(downloadId:string):Promise<void>{
    const owner=submitted.get(downloadId);
    if(owner&&operationCoordinator.cancelQueued(downloadId,owner))return;
    await controls.request(downloadId,"cancel");
  }

  return {
    getState,
    getAllStates,
    nativeProgressSource,
    acceptNativeProgress,
    activeAttempt:(id:string)=>controls.current(id),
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
