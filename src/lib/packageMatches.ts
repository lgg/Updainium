import type {TrackedSource} from "./catalog.ts";
import type {PackageIdentity} from "./packageIdentity.ts";
import {packageIdentityKey} from "./packageIdentity.ts";

function normalized(value:string):string{return value.toLowerCase().replace(/[^a-z0-9]/g,"");}
function names(p:PackageIdentity):string[]{
  const id=p.manager==="flatpak"?p.id.split("/")[1]??p.id:p.id;
  const last=id.split("/").at(-1)??id;
  const rpmName=p.manager==="dnf"?last.slice(0,last.lastIndexOf(".")):last;
  const leaf=p.manager==="dnf"?rpmName:(last.split(".").at(-1)??last);
  return [id,last,leaf,last.split(":")[0],rpmName].map(normalized).filter(n=>n.length>=3);
}
export function packageMatches(identity:PackageIdentity,sources:TrackedSource[]):{source:TrackedSource;kind:"exact"|"possible"}[]{
  const keys=new Set(names(identity));
  return sources.flatMap<{source:TrackedSource;kind:"exact"|"possible"}>(source=>{
    if(source.package&&packageIdentityKey(source.package)===packageIdentityKey(identity))return [{source,kind:"exact" as const}];
    if(source.package&&source.package.manager===identity.manager&&
      (["winget","msstore","scoop","chocolatey"].includes(identity.manager)?source.package.id.toLowerCase()===identity.id.toLowerCase():source.package.id===identity.id))return [{source,kind:"possible" as const}];
    const raw=source.package?names(source.package):[source.appIdentifier??"",source.repo.split("/").at(-1)??""].map(normalized);
    return raw.some(n=>keys.has(n))?[{source,kind:"possible" as const}]:[];
  });
}
/** Only the direct Linux dpkg identifier and an independently observed exact installed version establish ownership here. */
export function canReplaceTracking(source:TrackedSource,p:PackageIdentity,os:string|undefined,directVersion:string|null|undefined,nativeVersion:string|null|undefined):boolean{
  return os==="linux"&&p.manager==="apt"&&p.source==="dpkg"&&p.scope==="system"&&
    !source.package&&!source.privateProvider&&!source.portableDirectory&&!source.managedPortable&&
    source.installedVersionSource!=="manual"&&source.appIdentifier===p.id&&
    typeof directVersion==="string"&&!!directVersion&&directVersion===nativeVersion;
}

export function compatibleNativeMigration(old:PackageIdentity,target:PackageIdentity):boolean{
  if(packageIdentityKey(old)===packageIdentityKey(target))return false;
  if(["winget","msstore"].includes(old.manager))return old.manager===target.manager&&old.source===target.source&&old.id.toLowerCase()===target.id.toLowerCase()&&old.scope==="unknown"&&["user","system"].includes(target.scope);
  return old.manager==="dnf"&&target.manager==="dnf"&&old.id===target.id&&old.scope==="system"&&target.scope==="system"&&
    ((old.source==="rpmdb"&&target.source.startsWith("repo:"))||(target.source==="rpmdb"&&old.source.startsWith("repo:")));
}
/** A matching label is only a request for backend ownership verification. */
export function canRequestTrackingMigration(source:TrackedSource,p:PackageIdentity,os:string|undefined):boolean{
  if(source.package)return (os==="windows"||os==="linux")&&compatibleNativeMigration(source.package,p);
  if(os!=="linux"||p.scope!=="system"||source.privateProvider||source.portableDirectory||source.managedPortable||source.installedVersionSource==="manual"||!source.appIdentifier||source.launchArguments||source.launchEnvironment||source.pinnedVersion||source.skippedVersion||source.skippedVersions?.length)return false;
  return (p.manager==="apt"&&p.source==="dpkg"&&source.appIdentifier===p.id)||
    (p.manager==="dnf"&&p.source==="rpmdb"&&p.id.includes(".")&&source.appIdentifier===p.id.slice(0,p.id.lastIndexOf(".")));
}
