export const startupContractVersion=1;
export type StartupEntry={adapter:string;id:string;name:string;scope:string;kind:string;trigger:string;configured:string;runtime:string;target?:string|null;revision?:string|null;canToggle:boolean;canReview?:boolean;limitation?:string|null};
export type StartupAdapter={adapter:string;entries:StartupEntry[];complete:boolean;error?:string|null};
export type StartupInventory={contractVersion:number;adapters:StartupAdapter[];cancelled:boolean};
export function startupRows(inventory:StartupInventory|null,section:"all"|"application"|"service",query:string):StartupEntry[]{
 if(!inventory||inventory.contractVersion!==startupContractVersion)return [];
 const needle=query.trim().toLocaleLowerCase();
 return inventory.adapters.flatMap(a=>a.entries.map(e=>({...e,canToggle:e.canToggle&&a.complete&&!inventory.cancelled,canReview:e.canReview&&a.complete&&!inventory.cancelled}))).filter(e=>(section==="all"||(section==="service"?e.kind!=="application":e.kind==="application"))&&[e.name,e.id,e.adapter,e.scope,e.configured,e.runtime,e.trigger,e.target??""].some(v=>v.toLocaleLowerCase().includes(needle)));
}
export function canToggleStartup(row:StartupEntry):boolean{return row.canToggle&&!!row.revision&&/^[a-f0-9]{64}$/i.test(row.revision)&&["enabled","disabled"].includes(row.configured);}
