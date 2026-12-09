import contract from "./nativeManagerContract.json" with {type:"json"};
export const nativeManagerContractVersion=contract.version;
export type ManagerId = keyof typeof contract.managers;
export const managerIds=Object.keys(contract.managers) as ManagerId[];
const managerContract=(id:ManagerId):{scopes:string[];sources:string[];operations:Record<string,string[]>;queries:string[];options:string[]}=>contract.managers[id];
export function enabledManagerIds(value:unknown):ManagerId[]{
  return Array.isArray(value)?managerIds.filter(id=>value.includes(id)):[];
}
export function managerEnabled(value:unknown,id:string):boolean{
  return enabledManagerIds(value).some(item=>item===id);
}
export type PackageIdentity = {manager:ManagerId;id:string;source:string;scope:string;variant?:string};
export type NativePackage = {id:string;version?:string;source?:string;scope?:string;variant?:string;channel?:string};
export type NativeQueryResult = {manager:string;version?:string;packages:NativePackage[];truncated:boolean};
const component = (value:unknown):value is string => typeof value==="string" && value.length>0 && value.length<=256 && /^[A-Za-z0-9][A-Za-z0-9._+@:/-]*$/.test(value) && !value.split("/").some(part=>part===".."||part===".");
export function packageIdentity(value:unknown):PackageIdentity|undefined{
  if(!value||typeof value!=="object"||Array.isArray(value))return;
  const row=value as Record<string,unknown>;
  if(!managerIds.includes(row.manager as ManagerId)||!component(row.id)||!component(row.source)||!component(row.scope))return;
  const manager=row.manager as ManagerId;
  const descriptor=managerContract(manager);
  if(!descriptor.scopes.includes(row.scope)||descriptor.sources.length>0&&!descriptor.sources.includes(row.source))return;
  if(manager==="flatpak" && (!/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(row.source)||!["user","system"].includes(row.scope)||!/^([A-Za-z0-9][A-Za-z0-9_-]*\.)+[A-Za-z0-9][A-Za-z0-9_-]*$/.test(row.id)||typeof row.variant!=="string"||! /^[A-Za-z0-9][A-Za-z0-9._-]*\/[A-Za-z0-9][A-Za-z0-9._-]*$/.test(row.variant)))return;
  if(manager!=="flatpak"&&row.variant!==undefined)return;
  if((manager==="winget"||manager==="msstore")&&(row.source!==manager||!["user","machine"].includes(row.scope)||! /^[A-Za-z0-9][A-Za-z0-9._+-]*$/.test(row.id)))return;
  if(manager==="scoop"&&(!/^[A-Za-z0-9][A-Za-z0-9._+-]*$/.test(row.id)||!/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(row.source)||!["user","machine"].includes(row.scope)))return;
  if(manager==="chocolatey"&&(row.source!=="local"||row.scope!=="prefix"))return;
  if(manager==="homebrew"&&(!["formula","cask"].includes(row.source)||row.scope!=="prefix"||! /^[A-Za-z0-9][A-Za-z0-9._+@-]*\/[A-Za-z0-9][A-Za-z0-9._+@-]*\/[A-Za-z0-9][A-Za-z0-9._+@-]*$/.test(row.id)))return;
  if(manager==="macports"&&(row.source!=="macports"||row.scope!=="prefix"))return;
  if(manager==="snap"&&(row.source!=="snap"||row.scope!=="system"))return;
  if(manager==="apt"&&(row.source!=="apt"||row.scope!=="system"||! /^[a-z0-9][a-z0-9+.-]*:[a-z0-9][a-z0-9-]*$/.test(row.id)))return;
  if(manager==="dnf"&&(row.source!=="rpm"||row.scope!=="system"||! /^[A-Za-z0-9][A-Za-z0-9._+-]*\.[A-Za-z0-9_]+$/.test(row.id)))return;
  if(manager==="aur")return;
  if(manager==="pacman"&&(row.source!=="pacman"||row.scope!=="system"))return;
  return {manager,id:row.id,source:row.source,scope:row.scope,...(typeof row.variant==="string"?{variant:row.variant}:{})};
}
export function packageUrl(identity:PackageIdentity):string{
  return "pkg://"+identity.manager+"/"+encodeURIComponent(identity.id)+"?source="+encodeURIComponent(identity.source)+"&scope="+encodeURIComponent(identity.scope)+(identity.variant?"&variant="+encodeURIComponent(identity.variant):"");
}
// Windows package identifiers and Scoop bucket names are case-insensitive.
const caseInsensitiveManagers=new Set<ManagerId>(["winget","msstore","scoop","chocolatey"]);
export function packageIdentityKey(identity:PackageIdentity):string{
  return packageUrl(caseInsensitiveManagers.has(identity.manager)?{...identity,id:identity.id.toLowerCase(),source:identity.source.toLowerCase()}:identity);
}
export function packageUrlKey(url:string):string{
  const parsed=new URL(url);
  if(parsed.protocol!=="pkg:")return url;
  const id=packageIdentity({manager:parsed.hostname,id:decodeURIComponent(parsed.pathname.slice(1)),source:parsed.searchParams.get("source"),scope:parsed.searchParams.get("scope"),variant:parsed.searchParams.get("variant")??undefined});
  return id&&packageUrl(id)===url?packageIdentityKey(id):url;
}
export function validPackageSource(value:Record<string,unknown>):boolean{
  const identity=packageIdentity(value.packageIdentity);
  if(!identity)return false;
  return (value.nativeOptions===undefined||validNativeOptions(value.nativeOptions,identity))&&value.url===packageUrl(identity)&&value.repo===identity.manager+"/"+identity.id&&
    ["privateProvider","appIdentifier","portableDirectory","portableExecutable","launchArguments","launchEnvironment","downloadPath","sha256","assetExtension","assetPattern","assetArchitecture","assetPatternMode"].every(key=>value[key]===undefined)&&
    (value.assetUrl===undefined||value.assetUrl==="")&&(value.assetName===undefined||value.assetName==="");
}
export function identityFromRow(manager:string,row:NativePackage):PackageIdentity|undefined{
  return packageIdentity({manager,id:row.id,source:row.source,scope:row.scope,variant:row.variant});
}
export function installedPackageVersion(result:NativeQueryResult,identity:PackageIdentity):string|null|undefined{
  if(result.manager!==identity.manager)throw new Error("Package result belongs to a different manager.");
  const matched=result.packages.filter(row=>{const key=identityFromRow(result.manager,row);return key&&packageIdentityKey(key)===packageIdentityKey(identity);});
  if(matched.length>1)throw new Error("More than one installed package matches this identity.");
  if(matched.length===1)return matched[0].version||undefined;
  return result.truncated?undefined:null;
}
export const nativeUpdateManagers = new Set<ManagerId>(managerIds.filter(id=>managerContract(id).queries.includes("installed")&&managerContract(id).queries.includes("updates")));
export function nativeUpdateVersion(result:NativeQueryResult,identity:PackageIdentity):string|null|undefined{
  return installedPackageVersion(result,identity);
}
export type NativeActionKind="install"|"update"|"uninstall";
export const nativeArchitectures=["auto","x86","x64","arm64"] as const;
export type NativeArchitecture=typeof nativeArchitectures[number];
export type NativeOptions={architecture?:NativeArchitecture;interactive?:boolean;installVersion?:string;channel?:string;installLocation?:string};
export const nativeVersionValid=(value:unknown):value is string=>typeof value==="string"&&value.length<=256&&/^[A-Za-z0-9][A-Za-z0-9.+~:_-]*$/.test(value);
export const snapChannelValid=(value:unknown):value is string=>typeof value==="string"&&value.length<=128&&/^[a-zA-Z0-9][a-zA-Z0-9.-]*\/(stable|candidate|beta|edge)$/.test(value);
export function nativeLocationValid(value:unknown):value is string{
  if(typeof value!=="string"||new TextEncoder().encode(value).length>240||! /^[A-Za-z]:[\\/]/.test(value)||/[\u0000-\u001f\u007f-\u009f<>"|?*]/.test(value)||value.slice(3).includes(":"))return false;
  return value.slice(3).split(/[\\/]/).every(part=>part.length>0&&part!=="."&&part!==".."&&!/[. ]$/.test(part)&&!/^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])$/i.test(part.split(".")[0].trimEnd()));
}
export function validNativeOptions(value:unknown,identity:PackageIdentity):value is NativeOptions{
  if(!value||typeof value!=="object"||Array.isArray(value))return false;
  const row=value as Record<string,unknown>;
  if(identity.manager==="snap")return Object.keys(row).every(key=>key==="channel")&&(row.channel===undefined||snapChannelValid(row.channel));
  if(identity.manager!=="winget")return false;
  return Object.keys(row).every(key=>["architecture","interactive","installVersion","installLocation"].includes(key))&&(row.architecture===undefined||nativeArchitectures.includes(row.architecture as NativeArchitecture))&&(row.interactive===undefined||typeof row.interactive==="boolean")&&(row.installVersion===undefined||nativeVersionValid(row.installVersion))&&(row.installLocation===undefined||nativeLocationValid(row.installLocation));
}
export function nativeActionSupported(identity:PackageIdentity,kind:NativeActionKind):boolean{
  if(!packageIdentity(identity)||!managerContract(identity.manager).operations[identity.scope]?.includes(kind))return false;
  if(identity.manager==="scoop"&&identity.id.toLowerCase()==="scoop")return false;
  if(identity.manager==="chocolatey"&&identity.id.toLowerCase()==="chocolatey")return false;
  if(identity.manager==="snap")return /^(?=.*[a-z])[a-z0-9]+(?:-[a-z0-9]+)*$/.test(identity.id)&&identity.id.length<=40;
  return true;
}
export type DuplicateCandidate={repo:string;url?:string;packageIdentity?:PackageIdentity;appIdentifier?:string;portableDirectory?:string};
export type DuplicateMatch={repo:string;kind:"exact-package"|"different-scope-or-source"|"os-identifier"|"name-only"};
function nativeName(identity:PackageIdentity):string{
  const leaf=identity.id.split("/").at(-1)??identity.id;
  if(identity.manager==="apt")return leaf.split(":")[0];
  if(identity.manager==="dnf")return leaf.slice(0,leaf.lastIndexOf("."));
  if(identity.manager==="winget"||identity.manager==="flatpak")return leaf.split(".").at(-1)??leaf;
  return leaf;
}
function comparableName(value:string):string{return value.toLowerCase().replace(/[^a-z0-9]/g,"");}
export function packageDuplicateMatches(sources:DuplicateCandidate[],identity:PackageIdentity):DuplicateMatch[]{
  const key=packageIdentityKey(identity),name=comparableName(nativeName(identity));
  const result:DuplicateMatch[]=[];
  for(const source of sources){
    const other=source.packageIdentity;
    if(other&&packageIdentityKey(other)===key){result.push({repo:source.repo,kind:"exact-package"});continue;}
    if(other&&other.manager===identity.manager&&packageIdentityKey({...other,source:identity.source,scope:identity.scope,variant:identity.variant})===key){result.push({repo:source.repo,kind:"different-scope-or-source"});continue;}
    if(!other&&!source.portableDirectory&&source.appIdentifier&&(["apt","dnf","flatpak"].includes(identity.manager))&&source.appIdentifier===identity.id){result.push({repo:source.repo,kind:"os-identifier"});continue;}
    const candidate=other?nativeName(other):source.repo.split("/").at(-1)??source.repo;
    if(name.length>=2&&comparableName(candidate)===name)result.push({repo:source.repo,kind:"name-only"});
  }
  return result;
}
export function possiblePackageDuplicates(sources:DuplicateCandidate[],identity:PackageIdentity):string[]{
  return packageDuplicateMatches(sources,identity).map(match=>match.repo);
}
// Inventory rows must be uniquely selectable; pagination cannot change selections.
export function uniqueInventoryIdentities(result:NativeQueryResult):PackageIdentity[]{
  const unique=new Map<string,PackageIdentity|null>();
  for(const row of result.packages){
    const id=identityFromRow(result.manager,row);if(!id||!row.version)continue;
    const key=packageIdentityKey(id);
    unique.set(key,unique.has(key)?null:id);
  }
  return [...unique.values()].filter((id):id is PackageIdentity=>id!==null);
}
export function toggleInventorySelection(current:string[],key:string,checked:boolean,single=false):string[]{
  return checked?(single?[key]:[...new Set([...current,key])]):current.filter(value=>value!==key);
}
