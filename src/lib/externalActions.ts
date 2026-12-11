export {externalReleaseReview,externalVersionPolicy,applyExactVersionPolicy,versionPolicySignature} from "./releaseReview.ts";

export type ExternalKind = "open" | "add" | "library" | "search" | "refresh" | "review" | "launch" | "remove" | "settings" | "app" | "apps" | "native-track" | "native-install" | "native-update" | "native-uninstall" | "update" | "rollback" | "open-folder" | "release-history" | "release-review" | "install-tracked" | "uninstall" | "repair" | "version-policy" | "queue-review" | "queue-pause" | "queue-resume" | "queue-cancel" | "queue-skip" | "migration-review" | "catalog" | "subscribe-catalog";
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

export {createExternalConsumer} from "./externalConsumer.ts";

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
