<script lang="ts">
  import {open} from "@tauri-apps/plugin-dialog";
  import {onDestroy} from "svelte";
  import AurReview from "./AurReview.svelte";
  import { t } from "./i18n.ts";
  import type { TrackedSource } from "./catalog.ts";
  import {nativeOptionSupported,nativeArchitectures,nativeInitialVersionRequired,nativeUpdateAllowed,nativeVersionState,nativeActionSupported,nativeInstallAllowed,type PackageIdentity,type NativeArchitecture,type NativeOptions,type NativeActionKind} from "./packageIdentity.ts";
  import {skippedReleaseIdentities} from "./versionComparison.ts";
  import {reviewNativeAction} from "./nativeActionReview.ts";
  import {lifecycleAllowed} from "./trackedAuthority.ts";
  import {nativePresenceLabel} from "./libraryStatus.ts";

  let {source,identity,enabled,installed,installedComplete,updatesComplete,checking,checkingInstalled,busy,scheduled,actionRunning,hasUpdate,
    onOptions,onPin,onSkip,onUnskip,onCheck,onAction,onRemove}:{
    source:TrackedSource;identity:PackageIdentity;enabled:boolean;installed:string|null|undefined;
    installedComplete:boolean;updatesComplete:boolean;checking:boolean;checkingInstalled:boolean;busy:boolean;scheduled:boolean;actionRunning:boolean;hasUpdate:boolean;
    onOptions:(options:NativeOptions)=>void;onPin:(pin:boolean)=>void;onSkip:()=>void;onUnskip:(version:string)=>void;
    onCheck:()=>void;onAction:(kind:NativeActionKind)=>void;onRemove:()=>void;
  }=$props();
  let pickingLocation=$state(false),pickerError=$state(""),disposed=false;
  onDestroy(()=>{disposed=true;});
  const optionsDisabled=$derived(!enabled||busy||checking||checkingInstalled||scheduled||pickingLocation);
  const locationBinding=()=>JSON.stringify([source.id,identity,source.nativeOptions,installed]);
  async function chooseLocation(){
    if(optionsDisabled||installed!==null||!nativeOptionSupported(identity,"installLocation"))return;
    const binding=locationBinding();pickingLocation=true;pickerError="";
    try{
      const path=await open({directory:true,multiple:false,title:t("portable.chooseFolder")});
      if(!disposed&&binding===locationBinding()&&enabled&&!busy&&!checking&&!checkingInstalled&&!scheduled&&typeof path==="string")onOptions({...source.nativeOptions,installLocation:path});
    }catch(e){if(!disposed&&binding===locationBinding())pickerError=String(e);}
    finally{pickingLocation=false;}
  }
  const actionDisabled=$derived(optionsDisabled||scheduled);
  const observation=$derived({enabled,installed,installedComplete,updatesComplete});
  const actionReady=(kind:NativeActionKind)=>!!reviewNativeAction(source,observation,kind);
</script>

<div class="native-package-panel">
  <h2>{t("nativeManagers.installedVersion")}</h2>
  <p class="version">{t(nativePresenceLabel(enabled,installed,installedComplete,checkingInstalled))}</p>
  {#if typeof installed==="string"&&installed.trim()}<p>{t(installedComplete&&enabled&&!checkingInstalled?"nativeManagers.installedVersion":"nativeManagers.reportedVersion")}: <strong>{installed}</strong></p>{/if}
  {#if source.error}<p role="alert" class="error">{source.error}</p>{/if}
  <p class="hint">{t("nativeManagers.noReleaseAsset")}</p>
  {#if identity.manager==="aur"}{#key identity.id}<AurReview id={identity.id} disabled={actionDisabled}/>{/key}{/if}
  {#if !enabled}<p role="status">{t("nativeManagers.disabled")}</p>{/if}
  {#if !lifecycleAllowed(source)}<p class="hint">{t("trackedAuthority.blocked")}</p>{/if}

  <div class="actions">
    <button type="button" disabled={optionsDisabled||checkingInstalled} onclick={onCheck}>{t("cards.checkAgain")}</button>
    {#if nativeActionSupported(identity,"install")&&installed===null}
      <button class="primary" type="button" disabled={actionDisabled||!actionReady("install")} onclick={()=>onAction("install")}>{t("actions.install")}</button>
    {/if}
    {#if nativeActionSupported(identity,"update")&&hasUpdate}
      <button class="primary" type="button" disabled={actionDisabled||!actionReady("update")} onclick={()=>onAction("update")}>{t("actions.update")}</button>
    {/if}
    {#if nativeActionSupported(identity,"uninstall")&&installed}
      <button class="destructive" type="button" disabled={actionDisabled||!actionReady("uninstall")} onclick={()=>onAction("uninstall")}>{t("actions.uninstall")}</button>
    {/if}
    <button type="button" disabled={busy||scheduled} onclick={onRemove}>{t("nativeManagers.removeTracking")}</button>
  </div>
  {#if nativeOptionSupported(identity,"architecture")||nativeOptionSupported(identity,"interactive")||nativeOptionSupported(identity,"rpmRepository")||
    installed===null&&(nativeOptionSupported(identity,"installVersion")||nativeOptionSupported(identity,"installLocation")||nativeOptionSupported(identity,"channel"))}
    <div class="options">
      {#if nativeOptionSupported(identity,"architecture")}
        <label>{t("nativeManagers.architecture")}
          <select disabled={optionsDisabled} value={source.nativeOptions?.architecture??"auto"} onchange={event=>onOptions({...source.nativeOptions,architecture:event.currentTarget.value as NativeArchitecture})}>
            {#each nativeArchitectures as architecture}<option value={architecture}>{architecture}</option>{/each}
          </select>
        </label>
      {/if}
      {#if nativeOptionSupported(identity,"interactive")}
        <label class="checkbox"><input type="checkbox" checked={source.nativeOptions?.interactive===true} disabled={optionsDisabled} onchange={event=>onOptions({...source.nativeOptions,interactive:event.currentTarget.checked})}/>{t("nativeManagers.interactive")}</label>
      {/if}
      {#if nativeOptionSupported(identity,"rpmRepository")}
        <label>{t("nativeManagers.rpmRepository")}<input type="text" maxlength="128" placeholder="updates" disabled={optionsDisabled} value={source.nativeOptions?.rpmRepository??""} onchange={event=>onOptions({...source.nativeOptions,rpmRepository:event.currentTarget.value.trim()||undefined})}/></label>
        <p class="hint">{t("nativeManagers.rpmRepositoryHint")}</p>
      {/if}
      {#if installed===null&&nativeOptionSupported(identity,"installVersion")}
        <label>{t(nativeInitialVersionRequired(identity)?"nativeManagers.requiredInstallVersion":"nativeManagers.installVersion")}<input type="text" maxlength="256" disabled={optionsDisabled} value={source.nativeOptions?.installVersion??""} onchange={event=>onOptions({...source.nativeOptions,installVersion:event.currentTarget.value.trim()||undefined})}/></label>
      {/if}
      {#if installed===null&&nativeOptionSupported(identity,"installLocation")}
        <label>{t("nativeManagers.installLocation")}<input type="text" maxlength="240" placeholder="C:\Apps\Example" disabled={optionsDisabled} value={source.nativeOptions?.installLocation??""} onchange={event=>onOptions({...source.nativeOptions,installLocation:event.currentTarget.value.trim()||undefined})}/></label>
        <button type="button" disabled={optionsDisabled} onclick={chooseLocation}>{t("portable.chooseFolder")}</button>
        {#if pickerError}<p role="alert" class="error">{pickerError}</p>{/if}
      {/if}
      {#if installed===null&&nativeOptionSupported(identity,"channel")}
        <label>{t("nativeManagers.channel")}<input type="text" maxlength="128" placeholder="latest/stable" disabled={optionsDisabled} value={source.nativeOptions?.channel??""} onchange={event=>onOptions({...source.nativeOptions,channel:event.currentTarget.value.trim()||undefined})}/></label>
      {/if}
    </div>
  {/if}

  {#if enabled&&source.version&&installed&&(source.version!==installed||hasUpdate)}
    <p>{t(installedComplete&&updatesComplete&&source.releaseCheckSucceeded===true?"nativeManagers.availableVersion":"nativeManagers.lastReportedVersion",{version:source.version})}</p>
    {#if source.nativeInstalledRevision&&source.nativeTargetRevision}<p class="hint">{t("nativeManagers.revisionTransition",{from:source.nativeInstalledRevision,to:source.nativeTargetRevision})}</p>{/if}
    {#if !source.releaseCheckSucceeded||!updatesComplete||!installedComplete}<p role="status">{t("nativeManagers.incompleteUpdates")}</p>{/if}
    {#if !nativeUpdateAllowed(identity,source,source.version)}<p>{t("detail.releaseBlocked")}</p>{/if}
  {:else if enabled&&installedComplete&&updatesComplete&&!checkingInstalled&&nativeVersionState(source,installed)==="up-to-date"}
    <p>{t("nativeManagers.noReportedUpdates")}</p>
  {/if}

  <details class="policy"><summary>{t("detail.versionPolicy")}</summary><div class="actions">
    {#if installed||source.pinnedVersion}
      <button type="button" disabled={busy||checking||checkingInstalled||scheduled||(!enabled&&!source.pinnedVersion)||(!source.pinnedVersion&&!installedComplete)} onclick={()=>onPin(!source.pinnedVersion)}>{t(source.pinnedVersion?"nativeManagers.unpin":"nativeManagers.pin")}</button>
    {/if}
    {#if hasUpdate}<button type="button" disabled={optionsDisabled} onclick={onSkip}>{t("nativeManagers.skip")}</button>{/if}
    {#each skippedReleaseIdentities(source) as version}<button type="button" disabled={optionsDisabled} onclick={()=>onUnskip(version)}>{t("nativeManagers.unskip",{version})}</button>{/each}
  </div></details>
  {#if nativeActionSupported(identity,"install")&&installed===null&&!nativeInstallAllowed(source)}<p class="hint">{t("detail.releaseBlockedHint")}</p>{/if}
  {#if enabled&&!checking&&installed!==undefined&&(!installedComplete||(!!source.version&&source.version!==installed&&!updatesComplete))}<p role="status">{t("nativeManagers.incompleteMutation")}</p>{/if}
  {#if actionRunning}<p role="status">{t("nativeManagers.actionRunning")}</p>{/if}
</div>

<style>
  .native-package-panel {display:grid;gap:12px;padding:20px 24px;color:var(--text,#24212a);}
  h2 {margin:0;font-size:17px;font-weight:550;}
  p {margin:0;overflow-wrap:anywhere;font-size:14px;}
  .version {font-size:20px;font-weight:550;}
  .hint {color:var(--muted,#56515d);font-size:12px;}
  .error {color:var(--danger,#a12e31);}
  .options {display:grid;gap:10px;padding-block:12px;border-block:1px solid var(--border,#e9e0ec);}
  .policy{border:1px solid var(--border);padding:10px 12px;border-radius:10px}.policy summary{cursor:pointer}.policy[open] summary{margin-bottom:10px}button:focus-visible,input:focus-visible,select:focus-visible,summary:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
  label {display:grid;gap:5px;font-size:12px;color:var(--muted,#56515d);}
  label.checkbox {display:flex;align-items:center;gap:8px;}
  input:not([type="checkbox"]),select {min-width:0;width:100%;box-sizing:border-box;padding:9px 11px;border:1px solid var(--border,#e9e0ec);border-radius:10px;background:var(--surface-raised,#fffaff);color:var(--text,#24212a);font:inherit;}
  input[type="checkbox"] {accent-color:var(--accent,#705394);}
  .actions {display:flex;align-items:center;gap:8px;flex-wrap:wrap;}
  button {min-height:38px;border:1px solid var(--border,#e9e0ec);border-radius:18px;padding:7px 14px;background:var(--surface-raised,#fffaff);color:var(--text,#24212a);font:inherit;font-size:13px;cursor:pointer;}
  button:hover:not(:disabled) {background:var(--surface-muted,#eee7f0);}
  button.primary {background:var(--accent,#705394);border-color:transparent;color:var(--on-accent,#fff);}
  button.primary:hover:not(:disabled) {filter:brightness(.93);}
  button.destructive {color:var(--danger,#a12e31);}
  button:disabled,input:disabled,select:disabled {opacity:.55;cursor:not-allowed;}
  @media(max-width:600px){.native-package-panel{padding:16px;}}
</style>
