/** Cancellation is a UI decision, not just a successful native cancellation RPC.
 * A completion arriving after cancellation must not enable an import. */
export function inventoryResponseAllowed(current:string|null,requested:string,discarded:boolean,disposed:boolean,...nativeCancelled:[]|[unknown]):boolean{
 return !disposed&&!discarded&&current===requested&&(nativeCancelled.length===0||nativeCancelled[0]===false);
}
