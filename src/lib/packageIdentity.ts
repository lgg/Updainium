export const managerIds=["winget","msstore","scoop","chocolatey","brew","flatpak","snap","apt","dnf","pacman","aur","macports"] as const;
export type ManagerId=typeof managerIds[number]|`ext-${string}`;
export function validManagerId(value:unknown):value is ManagerId{return typeof value==="string"&&((managerIds as readonly string[]).includes(value)||/^ext-[a-z][a-z0-9-]{0,47}$/.test(value));}
export type PackageIdentity={manager:ManagerId;source:string;scope:"user"|"system"|"unknown";id:string};
export type InstalledPackage={identity:PackageIdentity;version:string};
export type ManagerInfo={id:ManagerId;name:string;available:boolean;enabled:boolean;inventory:boolean;search:boolean;updateCheck:boolean;contractVersion:number;external?:boolean};
const atom=(s:unknown):s is string=>typeof s==="string"&&/^[a-z0-9][a-z0-9._+:/@-]{0,255}$/i.test(s)&&!s.includes("..")&&!s.includes("://");
export function validPackageIdentity(value:unknown):value is PackageIdentity{
  if(!value||typeof value!=="object"||Array.isArray(value))return false;
  const p=value as Record<string,unknown>;
  return Object.keys(p).length===4&&validManagerId(p.manager)&&atom(p.id)&&atom(p.source)&&typeof p.scope==="string"&&["user","system","unknown"].includes(p.scope);
}
export function packageUrl(p:PackageIdentity):string{
  if(!validPackageIdentity(p))throw new Error("Invalid package identity.");
  return "updainium-package://"+p.manager+"/"+[p.source,p.scope,p.id].map(encodeURIComponent).join("/");
}
export function selectedPackages(items:InstalledPackage[],selected:Set<string>,existing:Set<string>):InstalledPackage[]{
  const seen=new Set(existing);
  return items.filter(item=>{
    if(!validPackageIdentity(item.identity)||typeof item.version!=="string"||!item.version.trim())return false;
    const key=packageUrl(item.identity);
    if(!selected.has(key)||seen.has(key))return false;
    seen.add(key);return true;
  });
}

export type PackageOptions={architecture?:"x86"|"x64"|"arm64";version?:string;location?:string};
export function validPackageOptions(value:unknown,identity:unknown):value is PackageOptions{
  if(!validPackageIdentity(identity)||identity.manager!=="winget"||identity.source!=="winget"||identity.scope==="unknown"||!value||typeof value!=="object"||Array.isArray(value))return false;
  const o=value as Record<string,unknown>;
  return Object.keys(o).every(k=>["architecture","version","location"].includes(k))&&
    (o.architecture===undefined||["x86","x64","arm64"].includes(String(o.architecture)))&&
    (o.version===undefined||(typeof o.version==="string"&&/^[a-z0-9][a-z0-9._+\-:~]{0,127}$/i.test(o.version)))&&
    (o.location===undefined||(typeof o.location==="string"&&o.location.length<=512&&/^[a-z]:\\[^/<>:"|?*\x00-\x1f\x7f]+$/i.test(o.location)&&o.location.slice(3).split("\\").every(p=>!!p&&p!=="."&&p!==".."&&!/[. ]$/.test(p))));
}
