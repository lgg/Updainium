export type TransferNavigationState={ownedTransfer:boolean;reviewOpen:boolean;conflictingMutation:boolean};
/** Only application-owned transfers can survive an internal route switch.
 * Never use this exception for full unload, a draft, or another mutation. */
export function mayNavigateOwnedTransfer(state:TransferNavigationState):boolean{
 return state.ownedTransfer&&!state.reviewOpen&&!state.conflictingMutation;
}
