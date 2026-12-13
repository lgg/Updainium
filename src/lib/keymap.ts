import {portableCombo,resolveCombo,uniqueShortcut,shortcutConflicts,reviewKeymap,validShortcutCommand} from "./shortcutModel.ts";
import {notifyObserver} from "./progressObservers.ts";
import { BaseDirectory } from "@tauri-apps/api/path";
import { exists, readTextFile, writeTextFile } from "@tauri-apps/plugin-fs";

export type Keymap = Record<string, string>;

export const defaultKeymap: Keymap = {
  "command.palette": "mod+shift+p",
  "source.check": "ctrl+shift+u",
};

export const isMac =
  typeof navigator !== "undefined" && /mac|iphone|ipad|ipod/i.test(navigator.platform);

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function normalizeCombo(input:string):string{return resolveCombo(input,isMac);}

const validKeymapCommand=validShortcutCommand;

export function normalizeKeymap(input: unknown): Keymap {
  if (!record(input)) return {};
  const result: Keymap = {};
  for (const [command, binding] of Object.entries(input)) {
    if (!validKeymapCommand(command)||typeof binding !== "string") continue;
    const normalized = portableCombo(binding);
    if (normalized!==undefined) result[command] = normalized;
  }
  return result;
}

type KeymapStatus={state:"loading"|"ready"|"degraded"|"unavailable";rejected:string[]};
let keymapStatus:KeymapStatus={state:"loading",rejected:[]};
export function getKeymapStatus():KeymapStatus{return {state:keymapStatus.state,rejected:[...keymapStatus.rejected]};}
export async function loadKeymap(): Promise<Keymap> {
  const defaults=normalizeKeymap(defaultKeymap);
  try{
    if(!await exists("keymap.json",{baseDir:BaseDirectory.AppConfig})){
      await writeTextFile("keymap.json",JSON.stringify(defaults,null,2),{baseDir:BaseDirectory.AppConfig});
      keymapStatus={state:"ready",rejected:[]};
      return defaults;
    }
    const text=await readTextFile("keymap.json",{baseDir:BaseDirectory.AppConfig});
    if(new TextEncoder().encode(text).length>128*1024)throw Error("Keymap too large.");
    const review=reviewKeymap(JSON.parse(text),defaults);
    keymapStatus={state:review.invalid?"unavailable":review.rejected.length?"degraded":"ready",rejected:review.rejected};
    return review.bindings;
  }catch{
    // Do not rewrite an unreadable or malformed file, or enable shortcuts that
    // might have been explicitly disabled in it.
    keymapStatus={state:"unavailable",rejected:[]};
    return {};
  }
}

let activeKeymap: Keymap = {};
const keymapObservers=new Set<()=>void>();
export function onKeymapChanged(listener:()=>void):()=>void{
  keymapObservers.add(listener);return ()=>{keymapObservers.delete(listener);};
}
let localKeymap: Keymap = {};
const pluginBindings=new Map<string,{binding:string}[]>();
function rebuildKeymap(){
  const logical=keymapStatus.state==="loading"||keymapStatus.state==="unavailable"?{}:{...Object.fromEntries([...pluginBindings].map(([id,stack])=>[id,stack[stack.length-1].binding])),...localKeymap};
  activeKeymap=Object.fromEntries(Object.entries(logical).map(([id,binding])=>[id,resolveCombo(binding,isMac)]));
  for(const listener of [...keymapObservers])if(keymapObservers.has(listener))notifyObserver(listener,undefined);
}

export function registerKeybinding(command: string, combo: string): () => void {
  const normalized = portableCombo(combo);
  if (!normalized||!validKeymapCommand(command)) throw Error("Invalid plugin keybinding.");
  const entry={binding:normalized},stack=pluginBindings.get(command)??[];
  stack.push(entry);pluginBindings.set(command,stack);rebuildKeymap();
  return () => {
    const current=pluginBindings.get(command);
    if(!current)return;
    const index=current.indexOf(entry);
    if(index<0)return;
    current.splice(index,1);
    if(!current.length)pluginBindings.delete(command);
    rebuildKeymap();
  };
}

export async function initKeymap(): Promise<Keymap> {
  localKeymap = await loadKeymap();
  rebuildKeymap();
  return activeKeymap;
}

export function getActiveKeymap(): Keymap {
  return activeKeymap;
}

export async function saveKeymap(keymap: Keymap): Promise<void> {
  const review=reviewKeymap(keymap,{});
  if(review.invalid||review.rejected.length)throw Error("Invalid keymap; no changes were saved.");
  const next=review.bindings;
  await writeTextFile("keymap.json", JSON.stringify(next, null, 2), {
    baseDir: BaseDirectory.AppConfig,
  });
  keymapStatus={state:"ready",rejected:[]};
  localKeymap={...normalizeKeymap(defaultKeymap),...next};rebuildKeymap();
}

export function eventToCombo(event: KeyboardEvent): string {
  const parts: string[] = [];
  if (event.metaKey) parts.push("meta");
  if (event.ctrlKey) parts.push("ctrl");
  if (event.altKey) parts.push("alt");
  if (event.shiftKey) parts.push("shift");
  const key = event.key === " " ? "space" : event.key==="+"?"plus":event.key.toLowerCase();
  parts.push(key);
  return normalizeCombo(parts.join("+"));
}

export function findCommandForKeymap(keymap: Keymap, combo: string): string | undefined {
  return uniqueShortcut(keymap,combo);
}

export function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName.toLowerCase();
  return (
    tag === "input" ||
    tag === "textarea" ||
    tag === "select" ||
    target.isContentEditable
  );
}

export function getKeymapConflicts(){return shortcutConflicts(activeKeymap);}
