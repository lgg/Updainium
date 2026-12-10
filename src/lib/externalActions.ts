import {validSourceId} from "./sourceId.ts";
import {validReviewTag} from "./releaseHistory.ts";

export type ExternalKind = "open" | "add" | "library" | "search" | "refresh" | "review" | "launch" | "remove" | "settings" | "app" | "apps" | "native-track" | "native-install" | "native-update" | "native-uninstall" | "update" | "rollback" | "open-folder" | "release-history" | "release-review";
export type ExternalAction = { kind: ExternalKind; payload: string | null };
export type PendingAction = { deliveryId: number; action: ExternalAction };
type Handler = (action: ExternalAction) => Promise<boolean>;
let handler: Handler | undefined;
const listeners = new Set<() => void>();

export function notifyExternalReady(): void {
  for (const listener of listeners) listener();
}
export function registerExternalHandler(next: Handler): () => void {
  handler = next;
  notifyExternalReady();
  return () => { if (handler === next) handler = undefined; };
}
export function onExternalReady(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}
export function dispatchToLibrary(action: ExternalAction): Promise<boolean> {
  return handler?.(action) ?? Promise.resolve(false);
}

export function createExternalConsumer(deps: {
  peek: () => Promise<PendingAction | null>;
  ack: (id: number) => Promise<void>;
  dispatch: Handler;
  onError: (error: unknown) => void;
}) {
  let running: Promise<void> | undefined;
  let requested = false;
  let stopped = false;
  let handledId: number | undefined;
  async function drain(): Promise<void> {
    try {
      while (requested && !stopped) {
        requested = false;
        while (!stopped) {
          const pending = await deps.peek();
          if (!pending || stopped) break;
          if (handledId !== pending.deliveryId) {
            if (!(await deps.dispatch(pending.action))) break;
            handledId = pending.deliveryId;
          }
          await deps.ack(pending.deliveryId);
          handledId = undefined;
        }
      }
    } catch (error) {
      requested = false;
      deps.onError(error);
    }
  }
  function wake(): Promise<void> {
    if (stopped) return Promise.resolve();
    requested = true;
    if (!running) {
      running = Promise.resolve().then(drain).finally(() => {
        running = undefined;
        if (requested && !stopped) void wake();
      });
    }
    return running;
  }
  return { wake, stop: () => { stopped = true; } };
}

export function externalImportUrls(action: ExternalAction): string[] {
  if (action.kind !== "app" && action.kind !== "apps") throw Error("Not an import action.");
  const data: unknown = JSON.parse(action.payload ?? "");
  const entries = action.kind === "app" ? [data] : data;
  if (!Array.isArray(entries) || !entries.length || entries.length > 1000) throw Error("Import must contain 1–1000 repositories.");
  return entries.map((item) => {
    if (!item || typeof item !== "object" || typeof (item as {url?: unknown}).url !== "string") {
      throw Error("Every imported application must include a repository URL.");
    }
    const url = new URL((item as {url:string}).url);
    if (url.protocol !== "https:" || url.username || url.password || url.search || url.hash ||
        url.pathname.split("/").filter(Boolean).length < 2) throw Error("Invalid imported repository URL.");
    // Untrusted imports never carry install paths, launch commands, credentials or environment.
    return url.href;
  });
}

export function externalReleaseReview(payload:string|null):{id:string;tag:string}{
  const raw:unknown=JSON.parse(payload??"null");
  if(!raw||typeof raw!=="object"||Array.isArray(raw))throw Error("Invalid release review.");
  const value=raw as Record<string,unknown>;
  if(Object.keys(value).length!==2||!Object.hasOwn(value,"id")||!Object.hasOwn(value,"tag")||!validSourceId(value.id)||!validReviewTag(value.tag))throw Error("Invalid release review.");
  return {id:value.id,tag:value.tag};
}
