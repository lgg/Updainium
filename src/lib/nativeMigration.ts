import {lifecycleAllowed} from "./trackedAuthority.ts";
import type {TrackedSource} from "./catalog.ts";
import {executionBinding} from "./sourceAuthorization.ts";
import {packageIdentity,packageUrl,packageIdentityKey,identityFromRow,installedPackageVersion,nativeMigrationBinding,validNativePolicy,type PackageIdentity,type NativeQueryResult} from "./packageIdentity.ts";
import {nativeDisplayVersion} from "./nativeVersionEvidence.ts";

export function migrationSourceSignature(source:TrackedSource):string{
  return JSON.stringify([source.id,source.repo,executionBinding(source),source.pinnedVersion,source.skippedVersion,source.skippedVersions,source.installationOrigin,source.privateCatalogOrigin,source.installedVersionSource,source.addedAt]);
}
export function migrationTargetVersion(source:TrackedSource,target:PackageIdentity,inventory:NativeQueryResult):string{
  const id=packageIdentity(target);
  const binding=source.appIdentifier;
  if(!lifecycleAllowed(source)||!id||!binding||source.trackingOnly===true||source.installedVersionSource==="manual"||source.privateProvider!==undefined||source.portableDirectory||source.packageIdentity||inventory.manager!==id.manager||inventory.truncated)throw new Error("Complete, unambiguous local installation evidence is required for a source switch.");
  const version=installedPackageVersion(inventory,id);
  if(!nativeDisplayVersion(version))throw new Error("The exact installed native package version is unknown.");
  let matchesBinding:(raw:string)=>boolean;
  const strategy=nativeMigrationBinding(id.manager);
  if(strategy==="windows-registry"){
    if(binding.toLowerCase()!==id.id.toLowerCase())throw new Error("The Windows uninstall registry identifier does not match the WinGet package ID.");
    matchesBinding=raw=>raw.toLowerCase()===binding.toLowerCase();
  }else if(strategy==="debian"){
    if(binding!==id.id&&binding!==id.id.split(":")[0])throw new Error("The installed Debian package identifier does not match the selected APT package.");
    matchesBinding=raw=>binding===raw||binding===raw.split(":")[0];
  }else if(strategy==="rpm"){
    const name=id.id.slice(0,id.id.lastIndexOf("."));
    if(binding!==id.id&&binding!==name)throw new Error("The direct RPM identifier does not match the selected architecture-qualified package.");
    matchesBinding=raw=>binding===raw||binding===raw.slice(0,raw.lastIndexOf("."));
  }else throw new Error("This manager does not expose a verified mapping from direct installation identifiers; tracking-only migration is unavailable.");
  const matches=inventory.packages.filter(row=>matchesBinding(row.id));
  const candidate=matches.length===1?identityFromRow(id.manager,matches[0]):undefined;
  if(!candidate||packageIdentityKey(candidate)!==packageIdentityKey(id))throw new Error("The installation identifier matches multiple packages, incomplete evidence or a different installation scope.");
  return version;
}
export type MigrationPreview={from:string;to:string;installed:string;replacement:TrackedSource};
export function previewNativeMigration(source:TrackedSource,target:PackageIdentity,oldVersion:string|null|undefined,newVersion:string|null|undefined,catalog:TrackedSource[],inventory:NativeQueryResult):MigrationPreview{
  const identity=packageIdentity(target);
  if(!identity||source.privateProvider!==undefined||source.portableDirectory||source.packageIdentity||!source.appIdentifier)throw new Error("Only detected non-portable direct installations can switch to an existing native package.");
  const confirmedVersion=migrationTargetVersion(source,identity,inventory);
  if(!oldVersion||!newVersion||oldVersion!==newVersion||confirmedVersion!==newVersion)throw new Error("Both installations must have the same independently detected exact version. Reinstall and incompatible-version migrations are not supported.");
  if(!validNativePolicy(source))throw Error("Invalid saved version policy; review it before switching sources.");
  const policies=[source.pinnedVersion,source.skippedVersion,...(source.skippedVersions??[])].filter((value):value is string=>!!value);
  if(policies.some(value=>value!==newVersion))throw Error("Clear or explicitly resolve provider-specific pin and skip policies before switching to native tracking.");
  const url=packageUrl(identity);
  if(catalog.some(row=>row.id!==source.id&&row.packageIdentity&&packageIdentityKey(row.packageIdentity)===packageIdentityKey(identity)))throw new Error("This native package is already tracked. No entries were merged.");
  const replacement:TrackedSource={id:source.id,repo:identity.manager+"/"+identity.id,url,packageIdentity:identity,
    version:"",assetName:"",assetUrl:"",checkedAt:"",error:"",lastKnownInstalledVersion:newVersion,installedVersionSource:"detected",
    addedAt:source.addedAt,installationOrigin:source.installationOrigin,ignoredUntil:source.ignoredUntil,ignoreIndefinitely:source.ignoreIndefinitely,
    ...(source.privateCatalogOrigin===true?{privateCatalogOrigin:true as const}:{}),
    // Preserve only policy identities that have an independently established
    // equivalence to the observed native version. Other release tags are
    // provider-specific and cannot silently become native version policies.
    ...(source.pinnedVersion===newVersion?{pinnedVersion:newVersion}:{}),
    ...(source.skippedVersion===newVersion?{skippedVersion:newVersion}:{}),
    ...(source.skippedVersions?.includes(newVersion)?{skippedVersions:[newVersion]}:{})};
  return {from:source.url,to:url,installed:newVersion,replacement};
}
