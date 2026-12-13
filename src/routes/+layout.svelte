<script lang="ts">
  import "../lib/nativeControls.css";
  import OperationCenter from "#lib/OperationCenter.svelte";
  import LibraryWorkspace from "#lib/LibraryWorkspace.svelte";
  import {resumeOrdinaryInstallWatches,stopOrdinaryInstallWatches} from "#lib/ordinaryInstallWatch";
  import { onMount, untrack, tick } from "svelte";
  import { startCatalogScheduler } from "#lib/sharedCatalogStore";
  import {isPermissionGranted as catalogNotificationPermission,sendNotification as sendCatalogNotification} from "@tauri-apps/plugin-notification";
  import { localSubscriptions } from "#lib/sharedCatalog";
  import { getSyncConfig, startSyncScheduler,syncBusy } from "#lib/gistSync.svelte";
  import { syncIdentity } from "#lib/gistSync";
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { listen } from "@tauri-apps/api/event";
  import { createLaneExternalConsumer, dispatchToLibrary, onExternalReady, type PendingAction } from "#lib/externalActions";
  import { fly } from "svelte/transition";
  import type { Snippet } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { open as openFileDialog, confirm as confirmDialog } from "@tauri-apps/plugin-dialog";
  import { exists, mkdir, remove, writeTextFile } from "@tauri-apps/plugin-fs";
  import { appConfigDir, BaseDirectory } from "@tauri-apps/api/path";
  import CommandPalette from "#lib/CommandPalette.svelte";
  import { registerCommand, executeCommand,listCommands } from "#lib/commands";
  import {hasBlockingModal} from "#lib/modalScope";
  import { listInstalledPlugins, loadUserPlugins } from "#lib/registry";
  import { hideSnackbar, showSnackbar, snackbar,setSnackbarInteraction } from "#lib/snackbar.svelte";
  import {
    getActiveThemeName,
    initThemeSystem,
    activateSafeAppearance,
    chooseThemeImport,
    installThemeCss,
    listInstalledThemes,
    setActiveTheme,
  } from "#lib/themes";
  import {
    eventToCombo,
    findCommandForKeymap,
    getActiveKeymap,
    initKeymap,
    isEditableTarget,
  } from "#lib/keymap";
  import { getSettings, loadSettings, isSettingsFileValid, isSettingsRestartRequired,drainSettingsWrites } from "#lib/settings.svelte";
  import {drainLibraryFilters} from "#lib/libraryFilterPersistence";
  import {guiShutdown,type ExitBlocker} from "#lib/guiShutdown";
  import {startupReadiness} from "#lib/startupReadiness";
  import { t } from "#lib/i18n";

  let { children }: { children: Snippet } = $props();
  let copiedNotice = $state<number|null>(null);
  let syncReady=$state(false);
  let closing=$state(false);
  let exitRequest:string|undefined;
  function clearExitRequest(resumeWatches=true){
    const wasClosing=exitRequest!==undefined;
    if(exitRequest!==undefined)guiShutdown.finish(exitRequest);
    exitRequest=undefined;closing=false;
    if(wasClosing&&resumeWatches)resumeOrdinaryInstallWatches();
  }
  async function prepareExit(id:string){
    if(!/^\d+$/.test(id))return;
    if(exitRequest!==undefined){
      if(BigInt(id)<=BigInt(exitRequest))return;
      clearExitRequest();
    }
    if(!guiShutdown.begin(id))return;
    exitRequest=id;closing=true;stopOrdinaryInstallWatches();
    let timer:ReturnType<typeof setTimeout>|undefined;
    try{
      await tick();
      const reason=await Promise.race([
        guiShutdown.prepare(id,async()=>{await drainLibraryFilters();await drainSettingsWrites();}),
        new Promise<ExitBlocker>(resolve=>{timer=setTimeout(()=>resolve("timeout"),10000);}),
      ]);
      if(exitRequest!==id)return;
      const approved=await invoke<boolean>("complete_gui_exit",{requestId:id,reason:reason??null});
      if(!approved&&exitRequest===id)clearExitRequest();
    }catch(error){
      if(exitRequest===id){
        try{await invoke("complete_gui_exit",{requestId:id,reason:"settings"});}catch{/* Native expiry remains fail-closed. */}
        if(exitRequest===id)clearExitRequest();
        showSnackbar(String(error),8000,"error");
      }
    }finally{if(timer!==undefined)clearTimeout(timer);}
  }
  onMount(()=>guiShutdown.register({check:()=>!syncReady||syncBusy()?"busy":undefined}));
  const syncKey=$derived.by(()=>{const config=getSyncConfig();return config?syncIdentity(config):"";});
  onMount(()=>{
    let disposed=false,timer:ReturnType<typeof setTimeout>|undefined;
    const stop=startupReadiness.onReady(()=>{
      timer=setTimeout(()=>{
        if(!disposed&&isSettingsFileValid()&&!guiShutdown.pending()){
          void invoke("confirm_self_update_ready").catch(error=>{if(!disposed)showSnackbar(String(error),6000,"error");});
        }
      },1500);
    });
    void loadSettings().then(async()=>{
      syncReady=true;await tick();
      if(!disposed&&isSettingsFileValid())startupReadiness.mark("settings");
    }).catch(error=>{if(!disposed)showSnackbar(String(error),6000,"error");});
    return()=>{disposed=true;stop();if(timer!==undefined)clearTimeout(timer);};
  });
  onMount(()=>{
    let disposed=false;
    void loadSettings().then(()=>{if(!disposed)resumeOrdinaryInstallWatches();}).catch(error=>{if(!disposed)showSnackbar(String(error),6000,"error");});
    return ()=>{disposed=true;stopOrdinaryInstallWatches();};
  });
  $effect(()=>{if(syncReady&&!closing&&syncKey&&isSettingsFileValid())return untrack(()=>startSyncScheduler(error=>showSnackbar(String(error),6000,"error")));});
  const catalogRefreshEnabled=$derived(localSubscriptions(getSettings().plugins.sharedCatalogs).some(row=>!row.paused&&(row.location.kind==="public"||!!row.credentialScope)));
  $effect(()=>{if(syncReady&&!closing&&catalogRefreshEnabled&&isSettingsFileValid())return untrack(()=>startCatalogScheduler(error=>showSnackbar(String(error),6000,"error"),{allowed:catalogNotificationPermission,send:async count=>{await sendCatalogNotification({title:"Updainium catalogs",body:`${count} new catalog entries are available for review.`});}}));});

  async function copyErrorMessage(): Promise<void> {
    try {
      const id=snackbar.id,message=snackbar.message;
      await navigator.clipboard.writeText(message);
      if(snackbar.id===id)copiedNotice=id;
      setTimeout(()=>{if(copiedNotice===id)copiedNotice=null;},2000);
    } catch (error) { showSnackbar(t("errors.couldNotCopyError",{error:String(error)}),6000,"error"); }
  }

  onMount(() => {
    let disposed=false,stop:(()=>void)|undefined;
    void (async()=>{
      try{
        const unlisten=await listen("safe-appearance-enabled",()=>{
          activateSafeAppearance();showSnackbar(t("themes.safeAppearanceActive"),10000);
        });
        if(disposed){unlisten();return;}
        stop=unlisten;
        await initThemeSystem();
        if(await invoke<boolean>("safe_appearance_enabled")){activateSafeAppearance();showSnackbar(t("themes.safeAppearanceActive"),10000);}
        if(!disposed)startupReadiness.mark("appearance");
      }catch(error){activateSafeAppearance();if(!disposed){showSnackbar(String(error),6000,"error");startupReadiness.mark("appearance");}}
    })();
    return()=>{disposed=true;stop?.();};
  });

  onMount(() => {
    let disposed = false;
    const unlisteners: (() => void)[] = [];
    const consumer = createLaneExternalConsumer({
      peek: lane => invoke<PendingAction | null>("peek_pending_deep_link",{lane}),
      dispatchControl:async action=>!guiShutdown.pending()?dispatchToLibrary(action):false,
      ack: (deliveryId) => invoke<void>("ack_pending_deep_link", { deliveryId }),
      dispatch: async (action) => {
        if(guiShutdown.pending())return false;
        if(action.kind==="catalog"||action.kind==="subscribe-catalog"){
          const query=new URLSearchParams({url:action.payload??"",intent:action.kind});
          await goto("/catalogs?"+query.toString());
          return page.url.pathname==="/catalogs"&&page.url.searchParams.get("url")===action.payload;
        }
        if(action.kind==="refresh"&&action.fromTray&&!action.payload)return dispatchToLibrary(action);
        if (page.url.pathname === "/settings" && action.kind === "settings") return true;
        if (page.url.pathname !== "/") await goto("/");
        return dispatchToLibrary(action);
      },
      onError: () => showSnackbar(t("external.deliveryError"), 6000, "error"),
    });
    const unregister = onExternalReady(() => { void consumer.wake(); });
    const register = (promise: Promise<() => void>) => promise.then((stop) => {
      if (disposed) stop(); else unlisteners.push(stop);
    }).catch(() => { if (!disposed) showSnackbar(t("external.deliveryError"), 6000, "error"); });
    void Promise.all([
      register(listen("deep-link://action", () => { void consumer.wake(); })),
      register(listen("external-command-error", () => showSnackbar(t("external.rejected"), 6000, "error"))),
      register(listen<string>("shutdown-request",({payload})=>{void prepareExit(payload);})),
      register(listen<{reason:string;requestId:string|null}>("shutdown-blocked", ({payload}) => {
        if(payload.requestId!==null&&payload.requestId!==exitRequest)return;
        if(payload.requestId!==null)clearExitRequest();
        const reason=payload.reason;
        showSnackbar(t("shutdown."+([ "transfer","native","startup","settings","frontend","draft","timeout","selfUpdate" ].includes(reason)?reason:"settings")), 8000, "error");
        void consumer.wake();
      })),
    ]).then(() => { if (!disposed) void consumer.wake(); });
    const window = getCurrentWindow();
    void register(window.onFocusChanged(({ payload }) => { if (payload) void consumer.wake(); }));
    return () => {
      disposed = true;
      consumer.stop();
      clearExitRequest(false);
      unregister();
      unlisteners.forEach((stop) => stop());
    };
  });

  // The native window event owns hide-on-close and only enables it after
  // a successful tray operation. No macOS-only API is invoked from the UI.
  onMount(() => {
    let disposed=false;
    void loadSettings().then(async()=>{
      if(disposed)return;
      try{await invoke("set_background_mode",{enabled:isSettingsFileValid()&&getSettings().backgroundEnabled});}
      catch(error){if(!disposed)showSnackbar(t("errors.couldNotApplyBackgroundSettings",{error:String(error)}),6000,"error");}
    });
    return()=>{disposed=true;};
  });

  onMount(() => {
    function onWindowKeydown(event: KeyboardEvent): void {
      if (guiShutdown.pending()||event.defaultPrevented||event.repeat||event.isComposing||isEditableTarget(event.target)||hasBlockingModal()) return;
      const command = findCommandForKeymap(getActiveKeymap(), eventToCombo(event));
      const reviewed=command?listCommands().find(item=>item.id===command):undefined;
      if (!reviewed) return;
      event.preventDefault();
      void executeCommand(reviewed.id,reviewed).catch(error=>showSnackbar(String(error),6000,"error"));
    }
    window.addEventListener("keydown", onWindowKeydown);
    let disposed=false;
    void initKeymap().then(()=>{if(!disposed)startupReadiness.mark("keymap");}).catch(error=>{if(!disposed)showSnackbar(String(error),6000,"error");});
    return () => {disposed=true;window.removeEventListener("keydown", onWindowKeydown);};
  });

  onMount(() => {
    const disposers = [
      registerCommand({
        id: "plugins.installLocal",
        title: t("commands.plugins.installLocal"),
        category: t("commands.plugins.category"),
        keywords: ["plugin", "add", "js"],
        run: installLocalPlugin,
      }),
      registerCommand({
        id: "plugins.listInstalled",
        title: t("commands.plugins.listInstalled"),
        category: t("commands.plugins.category"),
        keywords: ["plugin", "installed", "show"],
        run: listPlugins,
      }),
      registerCommand({
        id: "plugins.uninstall",
        title: t("commands.plugins.uninstall"),
        category: t("commands.plugins.category"),
        keywords: ["plugin", "remove", "delete"],
        run: uninstallPlugin,
      }),
      registerCommand({id:"themes.manager",title:t("themes.managerTitle"),category:t("commands.themes.category"),keywords:["theme","appearance","settings"],run:async()=>{await goto("/settings#themes-heading");}}),
      registerCommand({id:"themes.reset",title:t("themes.reset"),category:t("commands.themes.category"),keywords:["theme","default"],run:async()=>{await setActiveTheme(null);showSnackbar(t("themes.defaultTheme"));}}),
      registerCommand({
        id: "themes.installLocal",
        title: t("commands.themes.installLocal"),
        category: t("commands.themes.category"),
        keywords: ["theme", "css", "style", "install"],
        run: installThemeHandler,
      }),
      registerCommand({
        id: "themes.listInstalled",
        title: t("commands.themes.listInstalled"),
        category: t("commands.themes.category"),
        keywords: ["theme", "installed", "show", "css"],
        run: listThemesHandler,
      }),
      registerCommand({
        id: "themes.select",
        title: t("commands.themes.select"),
        category: t("commands.themes.category"),
        keywords: ["theme", "switch", "active", "apply"],
        run: selectThemeHandler,
      }),
      registerCommand({
        id: "themes.uninstall",
        title: t("commands.themes.uninstall"),
        category: t("commands.themes.category"),
        keywords: ["theme", "remove", "delete"],
        run: uninstallThemeHandler,
      }),
      registerCommand({
        id: "config.openSettingsJson",
        title: t("commands.config.openSettingsJson"),
        category: t("commands.config.category"),
        keywords: ["config", "json", "raw"],
        run: () => openConfigFile("settings.json"),
      }),
      registerCommand({
        id: "config.openKeymapJson",
        title: t("commands.config.openKeymapJson"),
        category: t("commands.config.category"),
        keywords: ["config", "json", "shortcuts", "raw"],
        run: () => openConfigFile("keymap.json"),
      }),
      registerCommand({
        id: "config.openStylesCss",
        title: t("commands.config.openStylesCss"),
        category: t("commands.config.category"),
        keywords: ["styles", "css", "custom", "theme"],
        run: () => openConfigFile("styles.css"),
      }),
      registerCommand({
        id: "config.openInitJs",
        title: t("commands.config.openInitJs"),
        category: t("commands.config.category"),
        keywords: ["init", "js", "script", "startup"],
        run: () => openConfigFile("init.js"),
      }),
    ];
    return () => disposers.forEach((dispose) => dispose());
  });

  async function openConfigFile(
    name: "settings.json" | "keymap.json" | "styles.css" | "init.js" | "theme",
  ): Promise<void> {
    const dir = await appConfigDir();
    const filePath = `${dir}/${name}`;
    if (name !== "init.js" && !(await exists(filePath))) {
      await mkdir(dir, { recursive: true });
      await writeTextFile(filePath, name.endsWith(".json") ? "{}" : "");
    }
    // Opening init.js via the system file association can execute it instead
    // of editing it. The native editor command is the only allowed route.
    try { await invoke("open_in_editor", { path: filePath }); }
    catch (error) { showSnackbar(String(error), 6000, "error"); }
  }

  async function listPlugins(): Promise<void> {
    const plugins = await listInstalledPlugins();
    showSnackbar(
      plugins.length
        ? t("plugins.installedList", { list: plugins.join("\n") })
        : t("plugins.noneInstalled"),
      10000,
    );
  }

  async function uninstallPlugin(): Promise<void> {
    const plugins = await listInstalledPlugins();
    if (!plugins.length) {
      showSnackbar(t("plugins.noneInstalled"));
      return;
    }

    const configDirectory = await appConfigDir();
    const pluginDirectory = `${configDirectory.replace(/[\\/]+$/, "")}/plugins`;
    const selected = await openFileDialog({
      defaultPath: pluginDirectory,
      multiple: false,
      filters: [{ name: t("plugins.filters.installedJs"), extensions: ["js"] }],
    });
    if (!selected || Array.isArray(selected)) return;

    const selectedPath = selected.replace(/\\/g, "/");
    const pluginPathPrefix = `${pluginDirectory.replace(/\\/g, "/")}/`;
    const name = selectedPath.startsWith(pluginPathPrefix)
      ? selectedPath.slice(pluginPathPrefix.length)
      : "";
    if (!name || name.includes("/") || !plugins.includes(name)) {
      throw new Error(t("plugins.chooseFromFolder"));
    }
    if (!(await confirmDialog(t("plugins.uninstallConfirm", { name })))) return;

    await remove(`plugins/${name}`, { baseDir: BaseDirectory.AppConfig });
    await loadUserPlugins(true);
    showSnackbar(t("plugins.uninstalled", { name }));
  }

  async function installLocalPlugin(): Promise<void> {
    if (!(await confirmDialog(t("plugins.trustLocalCode")))) return;
    const name = await invoke<string | null>("plugin_install_local");
    if (!name) return;
    await loadUserPlugins(true);
    showSnackbar(t("plugins.installedLocal", { name }));
  }

  async function installThemeHandler(): Promise<void> {
    const selected=await chooseThemeImport();
    if(!selected||!await confirmDialog(t("themes.installConfirm",{name:selected.name})))return;
    const state=await installThemeCss(selected.name,selected.css);
    const saved=state.themes.find(row=>row.name===selected.name);
    if(!saved)throw Error("Theme installation could not be verified.");
    await setActiveTheme(saved.name,saved.revision);
    showSnackbar(t("themes.installedAndApplied",{name:saved.name}));
  }

  async function listThemesHandler(): Promise<void> {
    const themes = await listInstalledThemes();
    const active = await getActiveThemeName();
    const message = themes.length
      ? t("themes.installedList", {
          list: themes
            .map((theme) => (theme === active ? `${theme} ${t("themes.activeSuffix")}` : theme))
            .join("\n"),
        })
      : t("themes.noneInstalled");
    showSnackbar(message, 10000);
  }

  async function selectThemeHandler():Promise<void>{await goto("/settings#themes-heading");}
  async function uninstallThemeHandler():Promise<void>{await goto("/settings#themes-heading");}

  type TooltipState = { text: string; x: number; y: number; flipped: boolean };
  let tooltip = $state<TooltipState | null>(null);
  let tooltipTarget: HTMLElement | null = null;
  let tooltipTimer: ReturnType<typeof setTimeout> | undefined;

  function tooltipOwner(node: EventTarget | null): HTMLElement | null {
    return node instanceof Element ? (node.closest("[data-tooltip]") as HTMLElement | null) : null;
  }

  function showTooltip(target: HTMLElement): void {
    clearTimeout(tooltipTimer);
    tooltipTarget = target;
    tooltipTimer = setTimeout(() => {
      const text = target.getAttribute("data-tooltip");
      if (!text || tooltipTarget !== target || !target.isConnected) return;
      const rect = target.getBoundingClientRect();
      const margin = 60;
      const x = Math.min(Math.max(rect.left + rect.width / 2, margin), window.innerWidth - margin);
      const flipped = rect.bottom + 40 > window.innerHeight;
      tooltip = { text, x, y: flipped ? rect.top - 6 : rect.bottom + 6, flipped };
    }, 300);
  }

  function hideTooltip(): void {
    clearTimeout(tooltipTimer);
    tooltipTarget = null;
    tooltip = null;
  }

  function onTooltipEnter(event: MouseEvent | FocusEvent): void {
    const owner = tooltipOwner(event.target);
    if (owner && owner !== tooltipTarget) showTooltip(owner);
  }

  function onTooltipLeave(event: MouseEvent | FocusEvent): void {
    const owner = tooltipOwner(event.target);
    if (!owner) return;
    const next = (event as MouseEvent).relatedTarget as Node | null;
    if (next && owner.contains(next)) return;
    hideTooltip();
  }
</script>

{#if closing}<div class="shutdown-status" role="status">{t("shutdown.preparing")}</div>{/if}
<div class="workspace-shell" inert={closing}>
<OperationCenter />
{#if isSettingsRestartRequired()}<div class="catalog-blocked" role="alert">{t("settings.restartRequired")}</div>{/if}
<div class="workspace-content"><LibraryWorkspace visible={page.url.pathname==="/"}/>{@render children()}</div>
</div>
<svelte:window
  onmouseover={onTooltipEnter}
  onmouseout={onTooltipLeave}
  onfocusin={onTooltipEnter}
  onfocusout={onTooltipLeave}
  onmousedown={hideTooltip}
  onkeydown={hideTooltip}
  onscroll={hideTooltip}
  onresize={hideTooltip}
/>
{#if tooltip}
  <div
    class="app-tooltip"
    class:flipped={tooltip.flipped}
    role="tooltip"
    style="left: {tooltip.x}px; top: {tooltip.y}px;"
  >{tooltip.text}</div>
{/if}
{#if !closing}<CommandPalette />{/if}
{#if snackbar.open}
  <div
    class="snackbar"
    class:error={snackbar.kind === "error"}
    role={snackbar.kind === "error" ? "alert" : "status"}
    aria-live={snackbar.kind === "error" ? "assertive" : "polite"}
    aria-atomic="true"
    onpointerenter={()=>setSnackbarInteraction("hover",true)}
    onpointerleave={()=>setSnackbarInteraction("hover",false)}
    onfocusin={()=>setSnackbarInteraction("focus",true)}
    onfocusout={event=>{if(!(event.relatedTarget instanceof Node)||!event.currentTarget.contains(event.relatedTarget))setSnackbarInteraction("focus",false);}}
    transition:fly={{ y: 16, duration: 200 }}
  >
    <span class="snackbar-label">{snackbar.message}{#if snackbar.pendingErrors||snackbar.overflow}<small> (+{snackbar.pendingErrors+snackbar.overflow})</small>{/if}</span>
    {#if snackbar.kind === "error"}
      <button class="snackbar-action" type="button" onclick={copyErrorMessage}>
        {copiedNotice===snackbar.id ? t("actions.copied") : t("actions.copy")}
      </button>
    {/if}
    <button class="snackbar-action" type="button" onclick={hideSnackbar}>{t("actions.dismiss")}</button>
  </div>
{/if}

<style>
  .shutdown-status{position:fixed;inset:auto 16px 16px;z-index:10000;padding:12px;border:1px solid var(--border);border-radius:8px;background:var(--surface);color:var(--text);text-align:center}
  .workspace-shell{height:100dvh;display:flex;flex-direction:column;overflow:hidden}.workspace-content{flex:1;min-height:0;min-width:0;overflow:auto;--workspace-height:100%}
  .catalog-blocked { flex:none;max-height:30dvh;overflow:auto;padding: 12px 20px; background: var(--surface); color: var(--text); border-bottom: 1px solid var(--border); font-weight: 600; }
  :global(:root) { color-scheme:light; --base-page:#fff8ff; --page:var(--base-page); --base-surface:#f7f0f8; --surface:var(--base-surface); --base-surface-raised:#fffaff; --surface-raised:var(--base-surface-raised); --base-surface-muted:#eee7f0; --surface-muted:var(--base-surface-muted); --base-text:#24212a; --text:var(--base-text); --base-muted:#56515d; --muted:var(--base-muted); --base-subtle:#625b69; --subtle:var(--base-subtle); --base-border:#e9e0ec; --border:var(--base-border); --base-accent:#705394; --accent:var(--base-accent); --base-accent-strong:#60427f; --accent-strong:var(--base-accent-strong); --base-on-accent:#ffffff; --on-accent:var(--base-on-accent); --base-danger:#a12e31; --danger:var(--base-danger); }
  :global(body) { margin:0; background:var(--page); color:var(--text); font:14px/1.45 "Roboto","Segoe UI",sans-serif; }
  :global(*) { box-sizing:border-box; }
  @media (prefers-color-scheme: dark) {
    :global(:root) { color-scheme:dark; --base-page:#151217; --page:var(--base-page); --base-surface:#201d23; --surface:var(--base-surface); --base-surface-raised:#252128; --surface-raised:var(--base-surface-raised); --base-surface-muted:#302b34; --surface-muted:var(--base-surface-muted); --base-text:#f0eaf3; --text:var(--base-text); --base-muted:#c4bbc9; --muted:var(--base-muted); --base-subtle:#a29aa8; --subtle:var(--base-subtle); --base-border:#39333d; --border:var(--base-border); --base-accent:#d2b7ff; --accent:var(--base-accent); --base-accent-strong:#c5a6fb; --accent-strong:var(--base-accent-strong); --base-on-accent:#241832; --on-accent:var(--base-on-accent); --base-danger:#ff9494; --danger:var(--base-danger); }
  }
  .app-tooltip {
    position: fixed;
    z-index: 2147483000;
    transform: translateX(-50%);
    padding: 6px 10px;
    border-radius: 6px;
    background: #3b3940;
    color: #fff;
    font-size: 12px;
    font-weight: 500;
    line-height: 1.2;
    white-space: normal;
    max-width:min(360px,calc(100vw - 24px));
    overflow-wrap:anywhere;
    pointer-events: none;
    box-shadow: 0 2px 8px rgb(0 0 0 / 25%);
    animation: app-tooltip-in 0.15s ease;
  }
  .app-tooltip.flipped { transform: translate(-50%, -100%); }
  @keyframes app-tooltip-in {
    from { opacity: 0; }
    to { opacity: 1; }
  }
  .snackbar { position: fixed; right: 0; bottom: 24px; left: 0; z-index: 60; display: flex; width: fit-content; max-width: min(560px, calc(100vw - 40px)); max-height: 60vh; align-items: center; gap: 8px; margin: 0 auto; overflow-y: auto; padding: 12px 10px 12px 18px; border-radius: 10px; background: #2f2b36; box-shadow: 0 8px 24px rgb(24 19 32 / 28%); color: #f4f1f8; font: 13px/1.45 "Roboto", "Segoe UI", sans-serif; white-space: pre-line; }
  .snackbar.error { background: #7f2c2c; color: #fff; }
  .snackbar-label { min-width: 0; overflow-wrap:anywhere; }
  .snackbar-action { flex: 0 0 auto; padding: 8px 14px; border: 0; border-radius: 7px; background: transparent; color: #d2b7ff; font: inherit; font-size: 12px; font-weight: 650; cursor: pointer; }
  .snackbar.error .snackbar-action { color: #ffe0e0; }
  .snackbar-action:hover { background: rgb(255 255 255 / 10%); }
  .snackbar-action:focus-visible { outline: 2px solid currentColor; outline-offset: 2px; }
</style>
