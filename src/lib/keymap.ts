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

export function normalizeCombo(input: string): string {
  if(typeof input!=="string"||input.length>128||/[\x00-\x1f\x7f-\x9f]/.test(input))return "";
  const parts = input.toLowerCase().split("+").map(part=>part.trim());
  if(parts.length>5||parts.some(part=>!part))return "";
  const key = parts.pop() ?? "";
  const modifierNames=["meta","cmd","command","mod","ctrl","alt","shift"];
  if (!key||modifierNames.includes(key)||parts.some(part=>!modifierNames.includes(part))||new Set(parts).size!==parts.length) return "";
  const modifiers = new Set(parts);
  if (modifiers.has("cmd") || modifiers.has("command")) modifiers.add("meta");
  if (modifiers.has("mod")) {
    if (isMac) modifiers.add("meta");
    else modifiers.add("ctrl");
  }
  const ordered = ["meta", "ctrl", "alt", "shift"].filter((modifier) =>
    modifiers.has(modifier),
  );
  ordered.push(key);
  return ordered.join("+");
}

function validKeymapCommand(value:string):boolean{
  return typeof value==="string"&&value.trim()===value&&/^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(value)&&!["constructor","prototype","__proto__"].includes(value);
}

export function normalizeKeymap(input: unknown): Keymap {
  if (!record(input)) return {};
  const result: Keymap = {};
  for (const [command, binding] of Object.entries(input)) {
    if (!validKeymapCommand(command)||typeof binding !== "string") continue;
    const normalized = normalizeCombo(binding);
    if (normalized) result[command] = normalized;
  }
  return result;
}

export async function loadKeymap(): Promise<Keymap> {
  const defaults = normalizeKeymap(defaultKeymap);
  try {
    const fileExists = await exists("keymap.json", { baseDir: BaseDirectory.AppConfig });
    if (!fileExists) {
      try {
        await writeTextFile("keymap.json", JSON.stringify(defaults, null, 2), {
          baseDir: BaseDirectory.AppConfig,
        });
      } catch {}
      return defaults;
    }
    const text = await readTextFile("keymap.json", { baseDir: BaseDirectory.AppConfig });
    return { ...defaults, ...normalizeKeymap(JSON.parse(text)) };
  } catch {
    return defaults;
  }
}

let activeKeymap: Keymap = {};
let localKeymap: Keymap = normalizeKeymap(defaultKeymap);
const pluginBindings=new Map<string,{binding:string}[]>();
function rebuildKeymap(){
  activeKeymap={...Object.fromEntries([...pluginBindings].map(([id,stack])=>[id,stack[stack.length-1].binding])),...localKeymap};
}

export function registerKeybinding(command: string, combo: string): () => void {
  const normalized = normalizeCombo(combo);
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
  const next=normalizeKeymap(keymap);
  await writeTextFile("keymap.json", JSON.stringify(next, null, 2), {
    baseDir: BaseDirectory.AppConfig,
  });
  localKeymap={...normalizeKeymap(defaultKeymap),...next};rebuildKeymap();
}

export function eventToCombo(event: KeyboardEvent): string {
  const parts: string[] = [];
  if (event.metaKey) parts.push("meta");
  if (event.ctrlKey) parts.push("ctrl");
  if (event.altKey) parts.push("alt");
  if (event.shiftKey) parts.push("shift");
  const key = event.key === " " ? "space" : event.key.toLowerCase();
  parts.push(key);
  return normalizeCombo(parts.join("+"));
}

export function findCommandForKeymap(keymap: Keymap, combo: string): string | undefined {
  for (const [command, binding] of Object.entries(keymap)) {
    if (binding === combo) return command;
  }
  return undefined;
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
