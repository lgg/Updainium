export {externalReleaseReview,externalVersionPolicy,applyExactVersionPolicy,versionPolicySignature} from "./releaseReview.ts";

export type ExternalKind = "open" | "add" | "library" | "search" | "refresh" | "review" | "launch" | "remove" | "settings" | "app" | "apps" | "native-track" | "native-install" | "native-update" | "native-uninstall" | "update" | "rollback" | "open-folder" | "release-history" | "release-review" | "install-tracked" | "uninstall" | "repair" | "version-policy" | "queue-review" | "queue-pause" | "queue-resume" | "queue-cancel" | "queue-skip" | "migration-review" | "catalog" | "subscribe-catalog";
export type ExternalAction = { kind: ExternalKind; payload: string | null; fromTray?: boolean };
export type PendingAction = { deliveryId: number; action: ExternalAction; fromTray?: boolean };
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

export {createExternalConsumer,createLaneExternalConsumer} from "./externalConsumer.ts";

export {externalImportUrls} from "./externalImport.ts";
