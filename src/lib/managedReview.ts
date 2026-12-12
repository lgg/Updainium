export type ManagedSourceBinding={id:string;url:string;portableDirectory?:string;portableExecutable?:string;installerDirectory?:string;privateProvider?:unknown;trackingOnly?:boolean;updateAuthority?:unknown;packageIdentity?:unknown;appIdentifier?:string;launchArguments?:string;launchEnvironment?:string};
export type ManagedOperation=<T>(operation:()=>Promise<T>)=>Promise<T>;
export function managedReviewKey(source:ManagedSourceBinding,operationTarget:string):string{
 return JSON.stringify([source.id,source.url,source.portableDirectory??null,source.portableExecutable??null,source.installerDirectory??null,source.privateProvider??null,source.trackingOnly??false,source.updateAuthority??null,source.packageIdentity??null,source.appIdentifier??null,source.launchArguments??null,source.launchEnvironment??null,operationTarget]);
}
/** Closing a review invalidates work not yet handed to the native transaction. */
export function managedReviewActive(reviewed:string,current:string,disposed:boolean):boolean{
 return !disposed&&reviewed===current;
}
export type LeftoverReviewRow={path:string;kind:string;location?:string|null;revision?:string|null;reason?:string|null};
export const cleanupSelectionLimit=8;
export function isSelectableLeftover(row:LeftoverReviewRow):boolean{
 return (row.kind==="managed-shortcut"||row.kind==="managed-retired-package")&&typeof row.location==="string"&&row.location.length>0&&row.location.length<=4096&&!/[\x00-\x1f\x7f-\x9f]/.test(row.location)&&typeof row.revision==="string"&&/^[a-f0-9]{64}$/i.test(row.revision)&&!row.reason;
}
export function reviewedLeftovers<T extends LeftoverReviewRow>(rows:readonly T[],selected:readonly string[],complete:boolean):T[]{
 if(complete!==true||selected.length===0||selected.length>cleanupSelectionLimit||new Set(selected).size!==selected.length)return [];
 const result:T[]=[];
 for(const id of selected){
  const found=rows.filter(row=>row.location===id);
  if(found.length!==1||!isSelectableLeftover(found[0]))return [];
  result.push({...found[0]});
 }
 return result;
}
