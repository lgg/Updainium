import { invoke } from "@tauri-apps/api/core";
import { themePreview, paletteScheme, contrastForeground } from "./themePreview.ts";
import { safeCss, themeName } from "./appearanceModel.ts";

const THEME_STYLE_ID = "updainium-active-theme";
const CUSTOM_STYLE_ID = "updainium-custom-styles";
const BASE_VARS_STYLE_ID = "updainium-base-variables";
// Default to suppressing optional CSS until native startup policy is known.
let safeAppearance=true;
let recoveryLatched=false;
export function activateSafeAppearance():void{
  recoveryLatched=true;safeAppearance=true;injectThemeCss("");injectCustomCss("");
}

const THEME_BRIDGE_CSS = `
:root, html, body {
  --page: var(--up-bg,var(--base-page)) !important;
  --surface: var(--up-surface,var(--base-surface)) !important;
  --surface-raised: var(--up-surface-raised,var(--up-surface,var(--base-surface-raised))) !important;
  --surface-muted: var(--up-surface-muted,var(--up-surface,var(--base-surface-muted))) !important;
  --text: var(--up-text,var(--base-text)) !important;
  --muted: var(--up-muted,var(--base-muted)) !important;
  --subtle: var(--up-subtle,var(--base-subtle)) !important;
  --border: var(--up-border,var(--base-border)) !important;
  --accent: var(--up-accent,var(--base-accent)) !important;
  --accent-strong: var(--up-accent,var(--base-accent)) !important;
}
body {
  background-color: var(--page) !important;
  color: var(--text) !important;
}
.app-shell, .main-content, .sidebar {
  background-color: var(--page) !important;
  border-color: var(--border) !important;
  color: var(--text) !important;
}
.topbar {
  background-color: color-mix(in srgb, var(--page) 88%, transparent) !important;
  border-color: var(--border) !important;
}
.system-card, .app-card, .detail-card, .detail-actions, .settings-group {
  background-color: var(--surface) !important;
  border-color: var(--border) !important;
  color: var(--text) !important;
}
.summary-card, .empty-filter, .empty-state {
  background-color: var(--surface-raised) !important;
  border-color: var(--border) !important;
  color: var(--text) !important;
}
.search-box {
  background-color: var(--surface-muted) !important;
  border-color: var(--border) !important;
  color: var(--text) !important;
}
.search-box input {
  color: var(--text) !important;
}
.brand, h1, h2, .app-name, .system-card strong, .summary-card strong, .setting-copy strong {
  color: var(--text) !important;
}
.sidebar-label, .system-label, .summary-label, .list-count, .repo-link, .breadcrumb, .crumb-slash, .setting-copy span {
  color: var(--subtle) !important;
}
.nav-item {
  color: var(--muted) !important;
}
.nav-item.active {
  color: var(--accent) !important;
  background-color: var(--surface-muted) !important;
}
.summary-icon.purple {
  background-color: var(--surface-muted) !important;
  color: var(--accent) !important;
}
.primary-button, .detail-install-button:not(.destructive) {
  background-color: var(--accent) !important;
  border-color: var(--accent) !important;
  color: var(--on-accent) !important;
}
.field input, .field select {
  background-color: var(--surface-raised) !important;
  border-color: var(--border) !important;
  color: var(--text) !important;
}
`;

function getOrCreateStyleElement(id: string): HTMLStyleElement | null {
  if (typeof document === "undefined") return null;
  let element = document.getElementById(id) as HTMLStyleElement | null;
  if (!element) {
    element = document.createElement("style");
    element.id = id;
    document.head.appendChild(element);
  }
  return element;
}

export function injectBaseVariables(): void {
  const element = getOrCreateStyleElement(BASE_VARS_STYLE_ID);
  if (element) element.textContent = "";
}

export function injectThemeCss(css: string): void {
  const element = getOrCreateStyleElement(THEME_STYLE_ID);
  if (!element) return;
  if (!safeAppearance && css.trim()) {
    const palette=themePreview(css),scheme=paletteScheme(palette),foreground=contrastForeground(palette.accent);
    const semantics=[scheme?"color-scheme:"+scheme+";--danger:"+(scheme==="dark"?"#ff9494":"#a12e31")+";":"",foreground?"--on-accent:"+foreground+";":""].join("");
    element.textContent = css + THEME_BRIDGE_CSS + (semantics?"\n:root {"+semantics+"}":"");
  } else {
    element.textContent = "";
  }
}

export function injectCustomCss(css: string): void {
  const element = getOrCreateStyleElement(CUSTOM_STYLE_ID);
  if (element) element.textContent = safeAppearance?"":css;
}


export type ThemeDescriptor={id:string;name:string;author:string;version:string;source:string;cssEntry:string;minAppVersion:string;maxAppVersionExclusive:string;tag:string;cssSha256:string};
export type InstalledTheme={name:string;css:string;revision:string;valid:boolean;descriptor?:ThemeDescriptor|null};
export type ThemeChoice={tag:string;version:string;asset:string;changelog:string;publishedSha256?:string|null};
export type ThemeDiscovery={source:string;choices:ThemeChoice[];complete:boolean};
export type RemoteThemePreview={descriptor:ThemeDescriptor;filename:string;css:string;packageSha256:string;publisherVerified:boolean;changelog:string};
export type ThemeState={active:string|null;themes:InstalledTheme[];warning:string|null};
let queue:Promise<unknown>=Promise.resolve();
const listeners=new Set<(state:ThemeState)=>void>();
function serial<T>(work:()=>Promise<T>):Promise<T>{
  const next=queue.then(work,work);queue=next;return next;
}
export function subscribeThemes(listener:(state:ThemeState)=>void):()=>void{listeners.add(listener);return()=>{listeners.delete(listener);};}
function publish(state:ThemeState):ThemeState{
  const row=state.themes.find(r=>r.name===state.active&&r.valid);
  injectThemeCss(row&&safeCss(row.css)?row.css:"");
  for(const listener of listeners){try{listener(state);}catch(error){console.error("Theme state observer failed",error);}}
  return state;
}
export function refreshThemes():Promise<ThemeState>{return serial(async()=>publish(await invoke<ThemeState>("theme_state")));}
export async function listInstalledThemes():Promise<string[]>{return (await refreshThemes()).themes.map(row=>row.name);}
export async function getActiveThemeName():Promise<string|null>{return (await refreshThemes()).active;}
export function setActiveTheme(name:string|null,expected?:string):Promise<void>{
  return serial(async()=>{
    if(name===null){publish(await invoke<ThemeState>("theme_apply",{name:null,expected:null}));return;}
    const state=await invoke<ThemeState>("theme_state");
    const row=state.themes.find(r=>r.name===name&&r.valid);
    if(name&&(!row||expected!==undefined&&row.revision!==expected))throw Error("Theme changed or is unavailable; preview again.");
    publish(await invoke<ThemeState>("theme_apply",{name,expected:row?.revision??null}));
  });
}
export async function loadActiveTheme():Promise<void>{const state=await refreshThemes();if(state.warning)throw Error(state.warning);}
export async function loadCustomStyles():Promise<void>{try{injectCustomCss(await invoke<string>("theme_custom_css"));}catch(error){injectCustomCss("");throw error;}}
export async function chooseThemeImport():Promise<{name:string;css:string}|null>{
  return invoke<{name:string;css:string}|null>("theme_pick_import");
}
export function installThemeCss(name:string,css:string):Promise<ThemeState>{
  return serial(async()=>{if(!themeName(name)||!safeCss(css))throw Error("Invalid theme CSS.");return publish(await invoke<ThemeState>("theme_install_css",{name,css}));});
}
export function uninstallTheme(name:string,expected?:string):Promise<void>{
  return serial(async()=>{
    const state=await invoke<ThemeState>("theme_state");
    const row=state.themes.find(r=>r.name===name);
    if(!row||expected!==undefined&&row.revision!==expected)throw Error("Theme changed; refresh before uninstalling.");
    publish(await invoke<ThemeState>("theme_uninstall",{name,expected:row.revision}));
  });
}
export async function initThemeSystem():Promise<void>{
  injectBaseVariables();
  getOrCreateStyleElement(THEME_STYLE_ID);
  getOrCreateStyleElement(CUSTOM_STYLE_ID);
  const nativeSafe=await invoke<boolean>("safe_appearance_enabled");
  if(nativeSafe===true)activateSafeAppearance();else if(nativeSafe===false&&!recoveryLatched)safeAppearance=false;
  if(safeAppearance)return;
  // Apply independently so a broken legacy theme does not suppress custom CSS.
  const results=await Promise.allSettled([loadActiveTheme(),loadCustomStyles()]);
  const errors=results.flatMap(r=>r.status==="rejected"?[String(r.reason)]:[]);
  if(errors.length)throw Error(errors.join("\n"));
}

export function discoverThemes(source:string,requestId?:string):Promise<ThemeDiscovery>{return invoke("theme_discover",{source,requestId});}
export function previewRemoteTheme(source:string,tag:string,requestId?:string):Promise<RemoteThemePreview>{return invoke("theme_preview_remote",{source,tag,requestId});}
export function installRemoteTheme(review:RemoteThemePreview,expected?:string):Promise<ThemeState>{
  return serial(async()=>publish(await invoke<ThemeState>("theme_install_remote",{source:review.descriptor.source,tag:review.descriptor.tag,packageSha256:review.packageSha256,expected:expected??null})));
}
