// Catalog configuration is not evidence of installed ownership or origin.
export type ConfiguredRoute = {
  packageIdentity?: {manager:string;source:string};
  portableDirectory?: string;
  trackingOnly?: boolean;
};
export type SystemCategory = {id:string;labelKey:string;manager?:string;count:number};
const MANAGERS = ["winget","msstore","scoop","chocolatey","homebrew","macports","flatpak","snap","apt","dnf","pacman","aur"] as const;
const BASE = [
  ["unclassified","systemCategories.unclassified"],
  ["tracking-only","systemCategories.trackingOnly"],
  ["managed-portable","systemCategories.managedPortable"],
  ["package-managers","systemCategories.packageManagers"],
  ["stores","systemCategories.stores"],
] as const;

export function configuredGroups(source:ConfiguredRoute):string[]{
  // An inconsistent configuration is never treated as proof of a managed route.
  const routes=Number(Boolean(source.packageIdentity))+Number(Boolean(source.portableDirectory))+Number(source.trackingOnly===true);
  if(routes!==1)return ["unclassified"];
  if(source.trackingOnly)return ["tracking-only"];
  if(source.portableDirectory)return ["managed-portable"];
  const manager=source.packageIdentity?.manager;
  if(!MANAGERS.some(id=>id===manager))return ["unclassified"];
  return [manager==="msstore"?"stores":"package-managers","manager:"+manager];
}

export function systemCategories(sources:readonly ConfiguredRoute[]):SystemCategory[]{
  const counts=new Map<string,number>();
  for(const source of sources)for(const id of configuredGroups(source))counts.set(id,(counts.get(id)??0)+1);
  return [
    ...BASE.map(([id,labelKey])=>({id,labelKey,count:counts.get(id)??0})),
    ...MANAGERS.map(manager=>({id:"manager:"+manager,labelKey:"systemCategories.manager",manager,count:counts.get("manager:"+manager)??0})),
  ];
}
export function validSystemCategory(value:unknown):value is string {
  return typeof value==="string"&&(value===""||BASE.some(([id])=>id===value)||MANAGERS.some(manager=>value==="manager:"+manager));
}
