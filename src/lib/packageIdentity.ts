import {validExactVersionPolicy} from "./versionIdentity.ts";
import contract from "./nativeManagerContract.json" with {type:"json"};
import {nativeVersionValid,nativeOperationVersionValid,nativeDisplayVersion} from "./nativeVersionEvidence.ts";
import {rpmRepositoryValid} from "./nativeRepositoryEvidence.ts";
export {rpmRepositoryValid,rpmRepositoryObservation} from "./nativeRepositoryEvidence.ts";
export {nativeVersionValid} from "./nativeVersionEvidence.ts";
export const nativeManagerContractVersion=contract.version;
export type ManagerId = keyof typeof contract.managers;
export const managerIds=Object.keys(contract.managers) as ManagerId[];
type IdentityContract={idPattern:string;sourcePattern:string;variantPattern:string|null;trackable:boolean;caseInsensitive:boolean;blockedIds:string[];maxIdLength:number;requiresLetter:boolean;nameStrategy:string;osIdentifierHint:boolean;migrationBinding:string|null};
type ManagerContract={scopes:string[];sources:string[];operations:Record<string,string[]>;queries:string[];options:string[];identity:IdentityContract;exactQuery:boolean;versionArguments:string[]};
const managerContract=(id:ManagerId):ManagerContract=>contract.managers[id];
const identityMatchers=new Map(managerIds.map(id=>{const rules=managerContract(id).identity;return [id,{id:new RegExp(rules.idPattern),source:new RegExp(rules.sourcePattern),variant:rules.variantPattern?new RegExp(rules.variantPattern):null}] as const;}));
export function nativeExactQuery(manager:ManagerId):boolean{return managerContract(manager).exactQuery;}
export function nativeMigrationBinding(manager:string):string|null{
  return managerIds.includes(manager as ManagerId)?managerContract(manager as ManagerId).identity.migrationBinding:null;
}
export function nativeOptionSupported(identity:PackageIdentity,option:keyof NativeOptions):boolean{return managerContract(identity.manager).options.includes(option);}
export function enabledManagerIds(value:unknown):ManagerId[]{
  return Array.isArray(value)?managerIds.filter(id=>value.includes(id)):[];
}
export function managerEnabled(value:unknown,id:string):boolean{
  return enabledManagerIds(value).some(item=>item===id);
}
export type PackageIdentity = {manager:ManagerId;id:string;source:string;scope:string;variant?:string};
export type NativePackage = {id:string;version?:string;source?:string;scope?:string;variant?:string;channel?:string;repository?:string;revision?:string};
export type NativeQueryResult = {manager:string;version?:string;packages:NativePackage[];truncated:boolean};
const component = (value:unknown):value is string => typeof value==="string" && value.length>0 && value.length<=256 && !/[\x00-\x1f\x7f-\x9f]/.test(value) && /^[A-Za-z0-9][A-Za-z0-9._+@:/-]*$/.test(value) && !value.split("/").some(part=>part===".."||part===".");
export function packageIdentity(value:unknown):PackageIdentity|undefined{
  if(!value||typeof value!=="object"||Array.isArray(value))return;
  const row=value as Record<string,unknown>;
  if(Object.keys(row).some(key=>!["manager","id","source","scope","variant"].includes(key)))return;
  if(!managerIds.includes(row.manager as ManagerId)||!component(row.id)||!component(row.source)||!component(row.scope))return;
  const manager=row.manager as ManagerId;
  const descriptor=managerContract(manager);
  if(!descriptor.scopes.includes(row.scope)||descriptor.sources.length>0&&!descriptor.sources.includes(row.source))return;
  const rules=descriptor.identity,match=identityMatchers.get(manager)!;
  if(!rules.trackable||row.id.length>rules.maxIdLength||!match.id.test(row.id)||!match.source.test(row.source)||(rules.requiresLetter&&!/[a-z]/.test(row.id)))return;
  if(match.variant?typeof row.variant!=="string"||!component(row.variant)||!match.variant.test(row.variant):row.variant!==undefined)return;
  return {manager,id:row.id,source:row.source,scope:row.scope,...(typeof row.variant==="string"?{variant:row.variant}:{})};
}
export function packageUrl(identity:PackageIdentity):string{
  return "pkg://"+identity.manager+"/"+encodeURIComponent(identity.id)+"?source="+encodeURIComponent(identity.source)+"&scope="+encodeURIComponent(identity.scope)+(identity.variant?"&variant="+encodeURIComponent(identity.variant):"");
}
export function canonicalPackageIdentity(identity:PackageIdentity):PackageIdentity{
  return managerContract(identity.manager).identity.caseInsensitive?{...identity,id:identity.id.toLowerCase(),source:identity.source.toLowerCase()}:identity;
}
export function packageIdentityKey(identity:PackageIdentity):string{return packageUrl(canonicalPackageIdentity(identity));}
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
    ["privateProvider","appIdentifier","portableDirectory","portableExecutable","installerDirectory","launchArguments","launchEnvironment","downloadPath","sha256","assetExtension","assetPattern","assetArchitecture","assetPatternMode"].every(key=>value[key]===undefined)&&
    (value.assetUrl===undefined||value.assetUrl==="")&&(value.assetName===undefined||value.assetName==="");
}
export function identityFromRow(manager:string,row:NativePackage):PackageIdentity|undefined{
  if(!row||typeof row.id!=="string")return;
  return packageIdentity({manager,id:row.id,source:row.source,scope:row.scope,variant:row.variant});
}
function observationName(manager:ManagerId,id:string):string{
  return managerContract(manager).identity.caseInsensitive?id.toLowerCase():id;
}
function incompleteIdentity(row:NativePackage,identity:PackageIdentity):boolean{
  return observationName(identity.manager,row.id)===observationName(identity.manager,identity.id)&&!identityFromRow(identity.manager,row);
}
function validInventoryEnvelope(result:NativeQueryResult):boolean{
  return !!result&&managerIds.includes(result.manager as ManagerId)&&typeof result.truncated==="boolean"&&Array.isArray(result.packages)&&result.packages.length<=10000&&result.packages.every(row=>!!row&&typeof row.id==="string"&&row.id.length>0&&row.id.length<=256&&!/[\x00-\x1f\x7f-\x9f]/.test(row.id));
}
export function conflictingPackageOwnership(row:NativePackage, identity:PackageIdentity):boolean{
  switch(identity.manager){
    case "scoop":return row.id.toLowerCase()===identity.id.toLowerCase()&&
      (row.source?.toLowerCase()!==identity.source.toLowerCase()||row.scope!==identity.scope);
    case "flatpak":return row.id===identity.id&&row.scope===identity.scope&&row.variant===identity.variant&&row.source!==identity.source;
    case "homebrew":return row.id!==identity.id&&row.id.split("/").at(-1)===identity.id.split("/").at(-1)&&row.source===identity.source;
    default:return false;
  }
}
export function installedPackageVersion(result:NativeQueryResult,identity:PackageIdentity):string|null|undefined{
  if(!validInventoryEnvelope(result)||!packageIdentity(identity)||result.manager!==identity.manager)throw new Error("Invalid package result or manager identity.");
  if(result.packages.some(row=>conflictingPackageOwnership(row,identity)||incompleteIdentity(row,identity)))throw new Error("Native package ownership is ambiguous or has changed.");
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
export type NativeOptions={architecture?:NativeArchitecture;interactive?:boolean;installVersion?:string;channel?:string;installLocation?:string;rpmRepository?:string};
export function nativeReviewedVersionValid(identity:PackageIdentity,kind:NativeActionKind,field:"installed"|"target",value:unknown):value is string{
  const args=managerContract(identity.manager).versionArguments;
  const commandArgument=kind==="update"&&field==="target"&&args.includes("updateTarget")||
    kind==="uninstall"&&field==="installed"&&args.includes("uninstallInstalled");
  if(identity.manager==="macports"&&kind==="uninstall"&&field==="installed"){
    return nativeOperationVersionValid(value,true)&&/^[A-Za-z0-9][A-Za-z0-9._-]*_[0-9]+(?:\+[A-Za-z0-9._-]+)*$/.test(value);
  }
  if(identity.manager==="dnf"&&commandArgument)return rpmVersionValid(value);
  return nativeOperationVersionValid(value,commandArgument);
}
const rpmVersionValid=(value:unknown):value is string=>nativeVersionValid(value)&&/^\d+:[A-Za-z0-9._+~]+-[A-Za-z0-9._+~]+$/.test(value)&&Number(value.split(":")[0])<=4294967295;
export const snapChannelValid=(value:unknown):value is string=>typeof value==="string"&&value.length<=128&&/^[a-zA-Z0-9][a-zA-Z0-9.-]*\/(stable|candidate|beta|edge)$/.test(value);
export function nativeLocationValid(value:unknown):value is string{
  if(typeof value!=="string"||new TextEncoder().encode(value).length>240||! /^[A-Za-z]:[\\/]/.test(value)||/[\u0000-\u001f\u007f-\u009f<>"|?*]/.test(value)||value.slice(3).includes(":"))return false;
  return value.slice(3).split(/[\\/]/).every(part=>part.length>0&&part!=="."&&part!==".."&&!/[. ]$/.test(part)&&!/^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])$/i.test(part.split(".")[0].trimEnd()));
}
export function validNativeOptions(value:unknown,identity:PackageIdentity):value is NativeOptions{
  if(!value||typeof value!=="object"||Array.isArray(value))return false;
  const row=value as Record<string,unknown>;
  const supported=managerContract(identity.manager).options;
  return supported.length>0&&Object.keys(row).every(key=>supported.includes(key))&&
    (row.architecture===undefined||nativeArchitectures.includes(row.architecture as NativeArchitecture))&&
    (row.interactive===undefined||typeof row.interactive==="boolean")&&
    (row.installVersion===undefined||(identity.manager==="dnf"?rpmVersionValid(row.installVersion):nativeVersionValid(row.installVersion)))&&
    (row.installLocation===undefined||nativeLocationValid(row.installLocation))&&
    (row.channel===undefined||snapChannelValid(row.channel))&&
    (row.rpmRepository===undefined||rpmRepositoryValid(row.rpmRepository));
}
export function nativeMutationReady(kind:NativeActionKind,installedComplete:boolean,updatesComplete:boolean):boolean{
  return installedComplete===true&&(kind!=="update"||updatesComplete===true);
}
export type NativeVersionPolicy={pinnedVersion?:string;skippedVersion?:string;skippedVersions?:string[]};
export function validNativePolicy(source:NativeVersionPolicy):boolean{return validExactVersionPolicy(source);}
export function nativeVersionBlocked(source:NativeVersionPolicy,version:string):boolean{
  return !validNativePolicy(source)||!nativeDisplayVersion(version)||Boolean(source.pinnedVersion&&source.pinnedVersion!==version)||source.skippedVersion===version||(source.skippedVersions??[]).includes(version);
}
export type NativeVersionState="unknown"|"not-installed"|"installed"|"up-to-date"|"update-available"|"blocked";
export function nativeRevisionValid(manager:string,value:unknown):value is string{
  return typeof value==="string"&&(manager==="flatpak"?/^[a-f0-9]{64}$/.test(value):manager==="snap"?/^[1-9][0-9]{0,18}$/.test(value)&&BigInt(value)<=9223372036854775807n:false);
}
export function nativeRevisionChanged(source:{packageIdentity?:PackageIdentity;nativeInstalledRevision?:string;nativeTargetRevision?:string}):boolean{
  const manager=source.packageIdentity?.manager??"";
  return nativeRevisionValid(manager,source.nativeInstalledRevision)&&nativeRevisionValid(manager,source.nativeTargetRevision)&&source.nativeInstalledRevision!==source.nativeTargetRevision;
}
export function nativeVersionState(source:NativeVersionPolicy&{version:string;releaseCheckSucceeded?:boolean;packageIdentity?:PackageIdentity;nativeInstalledRevision?:string;nativeTargetRevision?:string},installed:string|null|undefined):NativeVersionState{
  if(installed===null)return "not-installed";
  if(!nativeDisplayVersion(installed))return "unknown";
  if(source.releaseCheckSucceeded!==true||!nativeDisplayVersion(source.version))return "installed";
  const manager=source.packageIdentity?.manager??"";
  if(manager==="flatpak"||manager==="snap"){
    const current=source.nativeInstalledRevision,target=source.nativeTargetRevision;
    // An absent candidate revision is valid only for a complete no-update
    // observation, which stores the installed display version as latest.
    if(!nativeRevisionValid(manager,current))return "installed";
    if(target===undefined)return source.version===installed?"up-to-date":"installed";
    if(!nativeRevisionValid(manager,target))return "installed";
    if(current===target)return source.version===installed?"up-to-date":"installed";
  }else if(source.version===installed)return "up-to-date";
  return nativeVersionBlocked(source,source.version)?"blocked":"update-available";
}
export function nativeUpdateAllowed(identity:PackageIdentity,source:NativeVersionPolicy,version:string):boolean{
  if(nativeVersionBlocked(source,version))return false;
  // Floating native upgrades cannot guarantee the reviewed target after a
  // repository change. A pin or skip must not be bypassed by that race.
  return managerContract(identity.manager).versionArguments.includes("updateTarget")||
    (!source.pinnedVersion&&!source.skippedVersion&&!(source.skippedVersions?.length));
}
export function nativeInitialVersionRequired(identity:PackageIdentity):boolean{return ["apt","chocolatey","dnf"].includes(identity.manager);}
export function nativeInstallAllowed(source:{nativeOptions?:NativeOptions;pinnedVersion?:string;skippedVersion?:string;skippedVersions?:string[];packageIdentity?:PackageIdentity}):boolean{
  if(!validNativePolicy(source))return false;
  const requested=source.nativeOptions?.installVersion;
  if(source.packageIdentity&&nativeInitialVersionRequired(source.packageIdentity)&&!nativeVersionValid(requested))return false;
  const skipped=[...(source.skippedVersions??[]),...(source.skippedVersion?[source.skippedVersion]:[])];
  if(source.pinnedVersion&&requested!==source.pinnedVersion)return false;
  return skipped.length===0||!!requested&&!skipped.includes(requested);
}
function rpmCorePackage(id:string):boolean{
  const name=id.slice(0,id.lastIndexOf("."));
  return ["kernel","dnf","dnf5","rpm","glibc","systemd","libdnf","libdnf5","grub","grub2","shim","filesystem","basesystem","setup","bash","coreutils","sudo","polkit","selinux-policy","dracut","fedora-release","redhat-release","centos-stream-release","rocky-release","almalinux-release"].some(base=>name===base||name.startsWith(base+"-"));
}
export function nativeActionSupported(identity:PackageIdentity,kind:NativeActionKind):boolean{
  if(!packageIdentity(identity)||!managerContract(identity.manager).operations[identity.scope]?.includes(kind))return false;
  if(identity.manager==="chocolatey"&&/\.(?:config|nupkg|nuspec)$/i.test(identity.id))return false;
  if(identity.manager==="dnf"&&rpmCorePackage(identity.id))return false;
  return !managerContract(identity.manager).identity.blockedIds.includes(identity.id.toLowerCase());
}
export type DuplicateCandidate={repo:string;url?:string;packageIdentity?:PackageIdentity;appIdentifier?:string;portableDirectory?:string};
export type DuplicateMatch={repo:string;kind:"exact-package"|"different-scope-or-source"|"os-identifier"|"name-only"};
function nativeName(identity:PackageIdentity):string{
  const leaf=identity.id.split("/").at(-1)??identity.id;
  const strategy=managerContract(identity.manager).identity.nameStrategy;
  if(strategy==="colon-prefix")return leaf.split(":")[0];
  if(strategy==="dot-prefix")return leaf.slice(0,leaf.lastIndexOf("."));
  if(strategy==="dot-suffix")return leaf.split(".").at(-1)??leaf;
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
    if(!other&&!source.portableDirectory&&source.appIdentifier&&managerContract(identity.manager).identity.osIdentifierHint&&source.appIdentifier===identity.id){result.push({repo:source.repo,kind:"os-identifier"});continue;}
    const candidate=other?nativeName(other):source.repo.split("/").at(-1)??source.repo;
    if(name.length>=2&&comparableName(candidate)===name)result.push({repo:source.repo,kind:"name-only"});
  }
  return result;
}
export function possiblePackageDuplicates(sources:DuplicateCandidate[],identity:PackageIdentity):string[]{
  return packageDuplicateMatches(sources,identity).map(match=>match.repo);
}
// Inventory rows must be uniquely selectable; pagination cannot change selections.
function ownershipBucket(manager:string,row:NativePackage):string|undefined{
  if(manager==="scoop")return JSON.stringify([row.id.toLowerCase()]);
  if(manager==="flatpak")return JSON.stringify([row.id,row.scope,row.variant]);
  if(manager==="homebrew")return JSON.stringify([row.id.split("/").at(-1),row.source]);
}
export function uniqueInventoryIdentities(result:NativeQueryResult):PackageIdentity[]{
  if(!validInventoryEnvelope(result)||result.truncated)return [];
  const unique=new Map<string,PackageIdentity|null>();
  const ownership=new Map<string,NativePackage[]>();
  const incomplete=new Set<string>();
  for(const row of result.packages){
    const bucket=ownershipBucket(result.manager,row);
    if(bucket!==undefined){const rows=ownership.get(bucket)??[];rows.push(row);ownership.set(bucket,rows);}
    const id=identityFromRow(result.manager,row);
    if(!id){incomplete.add(observationName(result.manager as ManagerId,row.id));continue;}
    const key=packageIdentityKey(id);
    unique.set(key,unique.has(key)||!nativeDisplayVersion(row.version)?null:id);
  }
  return [...unique.values()].filter((id):id is PackageIdentity=>{
    if(!id||incomplete.has(observationName(id.manager,id.id)))return false;
    const bucket=ownershipBucket(id.manager,id);
    return bucket===undefined||!(ownership.get(bucket)??[]).some(row=>conflictingPackageOwnership(row,id));
  });
}
export function toggleInventorySelection(current:string[],key:string,checked:boolean,single=false):string[]{
  return checked?(single?[key]:[...new Set([...current,key])]):current.filter(value=>value!==key);
}
