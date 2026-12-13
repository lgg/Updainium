import { BaseDirectory } from "@tauri-apps/api/path";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { exists, readDir, readTextFile } from "@tauri-apps/plugin-fs";
import { registerCommand, type Command } from "./commands";
import { pluginRelativePath, compatiblePluginManifest, activateContributions,pluginDirectoryEntries } from "./pluginContract.ts";
export { satisfiesEngine } from "./pluginContract.ts";
import { isMac, registerKeybinding } from "./keymap";
import type { Provider } from "./providers/types";
import { registerProvider, isProvider, resetProviders } from "./providers/registry.ts";
export { registerProvider, resolveProvider, isBuiltInProvider } from "./providers/registry.ts";

export type PluginManifest = {
  id: string;
  version?: string;
  engines?: {
    updainium?: string;
    [key: string]: string | undefined;
  };
  main?: string;
  contributes?: {
    providers?: (string | Provider)[];
    commands?: (
      | string
      | Command
      | {
          id?: string;
          command?: string;
          title: string;
          category?: string;
          keywords?: string[];
          when?: () => boolean;
          run?: () => void | Promise<void>;
        }
    )[];
    keybindings?:
      | (
          | string
          | {
              command?: string;
              id?: string;
              key?: string;
              binding?: string;
              combo?: string;
              mac?: string;
            }
        )[]
      | Record<string, string>;
  };
};

type PluginLocation = {
  dir: string;
  options?: { baseDir?: BaseDirectory };
};

const MAX_PLUGIN_BYTES=1024*1024;
type PluginBudget={bytes:number;files:number};
async function readPluginSource(path:string,options:PluginLocation["options"],budget:PluginBudget):Promise<string>{
  if(++budget.files>128||budget.bytes>=8*MAX_PLUGIN_BYTES)throw Error("Plugin source budget exceeded.");
  const source=options?.baseDir===BaseDirectory.AppConfig
    ? await invoke<string>("plugin_read_source",{relative:pluginRelativePath(path.slice("plugins/".length))})
    : await readTextFile(path);
  const bytes=new TextEncoder().encode(source).length;
  budget.bytes+=bytes;
  if(bytes>MAX_PLUGIN_BYTES||budget.bytes>8*MAX_PLUGIN_BYTES)throw Error("Plugin source byte limit exceeded.");
  return source;
}
const loadedPlugins = new Map<string, (() => void)[]>();


function isCommand(value: unknown): value is Command {
  if (!value || typeof value !== "object") return false;
  const candidate = value as Partial<Command>;
  return (
    typeof candidate.id === "string" &&
    candidate.id.length > 0 &&
    typeof candidate.title === "string" &&
    candidate.title.length > 0 &&
    typeof candidate.run === "function" &&
    (candidate.category === undefined || typeof candidate.category === "string") &&
    (candidate.keywords === undefined ||
      (Array.isArray(candidate.keywords) &&
        candidate.keywords.every((keyword) => typeof keyword === "string"))) &&
    (candidate.when === undefined || typeof candidate.when === "function")
  );
}

function registerPluginModule(
  module: unknown,
  disposeCommands: (() => void)[],
): void {
  if (Array.isArray(module)) {
    for (const item of module) registerPluginModule(item, disposeCommands);
    return;
  }
  if (!module || typeof module !== "object") return;
  const candidate = module as { providers?: unknown; commands?: unknown };
  if (candidate.providers !== undefined || candidate.commands !== undefined) {
    if(candidate.providers!==undefined&&!Array.isArray(candidate.providers))throw Error("Invalid provider contributions.");
    if(candidate.commands!==undefined&&!Array.isArray(candidate.commands))throw Error("Invalid command contributions.");
    if (Array.isArray(candidate.providers)) {
      for (const provider of candidate.providers) {
        if (isProvider(provider)) disposeCommands.push(registerProvider(provider));
        else throw Error("Invalid contributed release provider.");
      }
    }
    if (Array.isArray(candidate.commands)) {
      for (const command of candidate.commands) {
        if (isCommand(command)) disposeCommands.push(registerCommand(command));
        else throw Error("Invalid contributed command.");
      }
    }
    return;
  }
  if (isProvider(module)) disposeCommands.push(registerProvider(module));
  else if (isCommand(module)) disposeCommands.push(registerCommand(module));
}

function importPlugin(source: string): Promise<unknown> {
  if (
    typeof URL !== "undefined" &&
    typeof URL.createObjectURL === "function" &&
    typeof window !== "undefined"
  ) {
    const url = URL.createObjectURL(new Blob([source], { type: "text/javascript" }));
    return import(/* @vite-ignore */ url).finally(() => URL.revokeObjectURL(url));
  }
  const encoded =
    typeof Buffer !== "undefined"
      ? Buffer.from(source).toString("base64")
      : btoa(unescape(encodeURIComponent(source)));
  return import(/* @vite-ignore */ `data:text/javascript;base64,${encoded}`);
}

async function loadManifestPlugin(
  pluginDir: string,
  manifest: PluginManifest,
  options: { baseDir?: BaseDirectory } | undefined,
  disposers: (() => void)[],
  budget:PluginBudget,
): Promise<void> {
  async function readSource(relativePath: string): Promise<string> {
    const cleanPath = pluginRelativePath(relativePath);
    const fullPath = `${pluginDir}/${cleanPath}`;
    return readPluginSource(fullPath,options,budget);
  }

  let mainExports: unknown = undefined;
  const mainFile = pluginRelativePath(manifest.main ?? "index.js");
  const mainExists = options?.baseDir
    ? await exists(`${pluginDir}/${mainFile}`, { baseDir: options.baseDir })
    : await exists(`${pluginDir}/${mainFile}`);

  if (!mainExists && manifest.main !== undefined) throw Error("Declared plugin entry point is missing");
  if (mainExists) {
    try {
      const source = await readSource(mainFile);
      const mod = await importPlugin(source);
      mainExports = (mod as { default?: unknown })?.default ?? mod;
      registerPluginModule(mainExports, disposers);
      if (typeof mainExports === "function") {
        await mainExports();
      } else if (
        mainExports &&
        typeof mainExports === "object" &&
        typeof (mainExports as { activate?: unknown }).activate === "function"
      ) {
        await (mainExports as { activate: () => void | Promise<void> }).activate();
      }
    } catch (error) { throw new Error("Plugin entry point failed",{cause:error}); }
  }

  if (manifest.contributes?.providers && Array.isArray(manifest.contributes.providers)) {
    for (const item of manifest.contributes.providers) {
      if (typeof item === "string") {
        try {
          const source = await readSource(item);
          const mod = await importPlugin(source);
          const candidate = (mod as { default?: unknown })?.default ?? mod;
          if (isProvider(candidate)) disposers.push(registerProvider(candidate));
          else if (Array.isArray(candidate)) {
            for (const p of candidate) {if(!isProvider(p))throw Error("Invalid contributed release provider.");disposers.push(registerProvider(p));}
          } else if (
            candidate &&
            typeof candidate === "object" &&
            Array.isArray((candidate as { providers?: unknown }).providers)
          ) {
            for (const p of (candidate as { providers: unknown[] }).providers) {
              if(!isProvider(p))throw Error("Invalid contributed release provider.");
              disposers.push(registerProvider(p));
            }
          } else throw Error("Invalid contributed release provider.");
        } catch (error) { throw new Error("Plugin provider contribution failed",{cause:error}); }
      } else if (isProvider(item)) {
        disposers.push(registerProvider(item));
      } else throw Error("Invalid contributed release provider.");
    }
  }

  if (manifest.contributes?.commands && Array.isArray(manifest.contributes.commands)) {
    for (const item of manifest.contributes.commands) {
      if (typeof item === "string") {
        try {
          const source = await readSource(item);
          const mod = await importPlugin(source);
          const candidate = (mod as { default?: unknown })?.default ?? mod;
          if (isCommand(candidate)) disposers.push(registerCommand(candidate));
          else if (Array.isArray(candidate)) {
            for (const c of candidate) {if(!isCommand(c))throw Error("Invalid contributed command.");disposers.push(registerCommand(c));}
          } else if (
            candidate &&
            typeof candidate === "object" &&
            Array.isArray((candidate as { commands?: unknown }).commands)
          ) {
            for (const c of (candidate as { commands: unknown[] }).commands) {
              if(!isCommand(c))throw Error("Invalid contributed command.");
              disposers.push(registerCommand(c));
            }
          } else throw Error("Invalid contributed command.");
        } catch (error) { throw new Error("Plugin command contribution failed",{cause:error}); }
      } else if (isCommand(item)) {
        disposers.push(registerCommand(item));
      } else if (item && typeof item === "object") {
        const def = item as Record<string, unknown>;
        const cmdId =
          typeof def.id === "string"
            ? def.id
            : typeof def.command === "string"
              ? def.command
              : "";
        const title = typeof def.title === "string" ? def.title : "";
        let runFn: (() => void | Promise<void>) | undefined =
          typeof def.run === "function" ? (def.run as () => void) : undefined;

        if (!runFn && mainExports && typeof mainExports === "object") {
          const exp = mainExports as Record<string, unknown>;
          const runs = (exp.commands ?? exp.runs ?? exp) as Record<string, unknown>;
          if (Object.hasOwn(runs,cmdId) && typeof runs[cmdId] === "function") {
            runFn = runs[cmdId] as () => void;
          } else if (Object.hasOwn(exp,"run") && typeof exp.run === "function") {
            runFn = () => (exp.run as (id: string) => void)(cmdId);
          }
        }

        if (cmdId && title && runFn) {
          disposers.push(
            registerCommand({
              id: cmdId,
              title,
              category: typeof def.category === "string" ? def.category : undefined,
              keywords:
                Array.isArray(def.keywords) &&
                def.keywords.every((k) => typeof k === "string")
                  ? (def.keywords as string[])
                  : undefined,
              when: typeof def.when === "function" ? (def.when as () => boolean) : undefined,
              run: runFn,
            }),
          );
        } else throw Error("Invalid or unresolved contributed command.");
      } else throw Error("Invalid contributed command.");
    }
  }

  if (manifest.contributes?.keybindings) {
    const kb = manifest.contributes.keybindings;
    if (Array.isArray(kb)) {
      for (const item of kb) {
        if (typeof item === "string") {
          try {
            const source = await readSource(item);
            const parsed = JSON.parse(source);
            if (!parsed || typeof parsed !== "object" || Array.isArray(parsed))throw Error("Invalid keybinding map.");
            for (const [cmd, combo] of Object.entries(parsed)) {
              if (typeof combo !== "string")throw Error("Invalid keybinding.");
              disposers.push(registerKeybinding(cmd, combo));
            }
          } catch (error) { throw new Error("Plugin keybinding contribution failed",{cause:error}); }
        } else if (item && typeof item === "object") {
          const def = item as Record<string, unknown>;
          const cmd =
            typeof def.command === "string"
              ? def.command
              : typeof def.id === "string"
                ? def.id
                : "";
          const combo =
            isMac && typeof def.mac === "string"
              ? def.mac
              : typeof def.key === "string"
                ? def.key
                : typeof def.binding === "string"
                  ? def.binding
                  : typeof def.combo === "string"
                    ? def.combo
                    : "";
          if (cmd && combo) {
            disposers.push(registerKeybinding(cmd, combo));
          } else throw Error("Invalid contributed keybinding.");
        } else throw Error("Invalid contributed keybinding.");
      }
    } else if (typeof kb === "object") {
      for (const [cmd, combo] of Object.entries(kb)) {
        if (typeof combo !== "string")throw Error("Invalid contributed keybinding.");
        disposers.push(registerKeybinding(cmd, combo));
      }
    }
  }
}

async function activatePlugin(id:string,activate:(disposers:(()=>void)[])=>Promise<void>):Promise<void>{
  loadedPlugins.set(id,await activateContributions(activate));
}

async function findPluginsInLocation(
  location: PluginLocation,
  appVersion: string,
  budget:PluginBudget,
): Promise<{ id: string; load: () => Promise<void> }[]> {
  const { dir, options } = location;
  const dirExists = options?.baseDir
    ? await exists(dir, { baseDir: options.baseDir })
    : await exists(dir);
  if (!dirExists) return [];

  const results: { id: string; load: () => Promise<void> }[] = [];

  const selfManifestPath = `${dir}/updainium.json`;
  const hasSelfManifest = options?.baseDir
    ? await exists(selfManifestPath, { baseDir: options.baseDir })
    : await exists(selfManifestPath);

  if (hasSelfManifest) {
    try {
      const text = await readPluginSource(selfManifestPath,options,budget);
      const manifest = JSON.parse(text) as PluginManifest;
      if (compatiblePluginManifest(manifest,appVersion)) {
        results.push({
          id: manifest.id,
          load: () => activatePlugin(manifest.id,disposers=>loadManifestPlugin(dir,manifest,options,disposers,budget)),
        });
      } else throw Error("Incompatible or invalid root plugin manifest");
    } catch (error) { console.error("Plugin operation failed", error); }
    return results;
  }

  const entries = options?.baseDir
    ? await readDir(dir, { baseDir: options.baseDir })
    : await readDir(dir);

  for (const entry of pluginDirectoryEntries(entries)) {
    const subManifestPath = `${dir}/${entry.name}/updainium.json`;
    const hasSubManifest = entry.isDirectory && (options?.baseDir
      ? await exists(subManifestPath, { baseDir: options.baseDir })
      : await exists(subManifestPath));

    if (hasSubManifest) {
      try {
        const text = await readPluginSource(subManifestPath,options,budget);
        const manifest = JSON.parse(text) as PluginManifest;
        if (compatiblePluginManifest(manifest,appVersion)) {
          results.push({
            id: manifest.id,
            load: () => activatePlugin(manifest.id,disposers=>loadManifestPlugin(`${dir}/${entry.name}`,manifest,options,disposers,budget)),
          });
          continue;
        }
      } catch (error) { console.error("Plugin operation failed", error); }
      continue;
    }

    if (entry.isFile && entry.name.endsWith(".js")) {
      results.push({
        id: entry.name,
        load: () => activatePlugin(entry.name,async disposers => {
          const source = await readPluginSource(`${dir}/${entry.name}`,options,budget);
          const mod: unknown = await importPlugin(source);
          const candidate = (mod as { default?: unknown })?.default ?? mod;
          registerPluginModule(candidate, disposers);
        }),
      });
    }
  }

  return results;
}

export async function listInstalledPlugins(): Promise<string[]> {
  const appVersion = await getVersion();
  const locations: PluginLocation[] = [];

  if (typeof import.meta !== "undefined" && import.meta.env?.DEV) {
    const devDir = (import.meta.env.VITE_DEV_PLUGINS_DIR as string | undefined) || "plugins";
    locations.push({ dir: devDir, options: undefined });
  }

  locations.push({ dir: "plugins", options: { baseDir: BaseDirectory.AppConfig } });

  const pluginIds: string[] = [];

  const budget:PluginBudget={bytes:0,files:0};
  for (const location of locations) {
    try {
      const plugins = await findPluginsInLocation(location, appVersion,budget);
      for (const plugin of plugins) {
        if (!pluginIds.includes(plugin.id)) {
          pluginIds.push(plugin.id);
        }
      }
    } catch (error) { console.error("Plugin operation failed", error); }
  }

  return pluginIds.sort((left, right) => left.localeCompare(right));
}

let loadingPlugins:Promise<void>|undefined;
let loaded=false;
let desiredRevision=0,loadedRevision=-1;
export function loadUserPlugins(reload=false):Promise<void>{
  if(reload)desiredRevision++;
  if(loadingPlugins)return loadingPlugins;
  if(loaded&&loadedRevision===desiredRevision)return Promise.resolve();
  loadingPlugins=(async()=>{
    do{
      const revision=desiredRevision;
      await reloadUserPlugins();
      loaded=true;loadedRevision=revision;
    }while(loadedRevision!==desiredRevision);
  })().finally(()=>{loadingPlugins=undefined;});
  return loadingPlugins;
}
async function reloadUserPlugins(): Promise<void> {
  const appVersion = await getVersion();
  for (const disposeCommands of [...loadedPlugins.values()].reverse()) {
    for (const dispose of [...disposeCommands].reverse()){
      try{dispose();}catch(error){console.error("Plugin disposal failed",error);}
    }
  }
  loadedPlugins.clear();
  resetProviders();

  const locations: PluginLocation[] = [];

  if (typeof import.meta !== "undefined" && import.meta.env?.DEV) {
    const devDir = (import.meta.env.VITE_DEV_PLUGINS_DIR as string | undefined) || "plugins";
    locations.push({ dir: devDir, options: undefined });
  }

  locations.push({ dir: "plugins", options: { baseDir: BaseDirectory.AppConfig } });

  const seenIds = new Set<string>();

  const budget:PluginBudget={bytes:0,files:0};
  for (const location of locations) {
    try {
      const plugins = await findPluginsInLocation(location, appVersion,budget);
      for (const plugin of plugins) {
        if (seenIds.has(plugin.id)) continue;
        try {
          await plugin.load();
          seenIds.add(plugin.id);
        } catch (error) { console.error("Plugin activation failed",plugin.id,error); }
      }
    } catch (error) { console.error("Plugin operation failed", error); }
  }
}


