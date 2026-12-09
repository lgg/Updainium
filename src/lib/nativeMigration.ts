import type {TrackedSource} from "./catalog.ts";
import {packageIdentity,packageUrl,packageIdentityKey,identityFromRow,installedPackageVersion,nativeMigrationBinding,type PackageIdentity,type NativeQueryResult} from "./packageIdentity.ts";

export function migrationSourceSignature(source:TrackedSource):string{
  return JSON.stringify([source.id,source.repo,source.url,source.privateProvider,source.appIdentifier,source.portableDirectory,source.portableExecutable,source.packageIdentity,source.nativeOptions,source.launchArguments,source.launchEnvironment,source.assetExtension,source.assetArchitecture,source.assetPattern,source.assetPatternMode,source.updateChannel,source.releaseTagPattern,source.versionExtractionPattern,source.versionExtractionSource,source.pinnedVersion,source.skippedVersion,source.skippedVersions]);
}
export function migrationTargetVersion(source:TrackedSource,target:PackageIdentity,inventory:NativeQueryResult):string{
  const id=packageIdentity(target);
  const binding=source.appIdentifier;
  if(!id||!binding||source.portableDirectory||source.packageIdentity||inventory.manager!==id.manager||inventory.truncated)throw new Error("Complete, unambiguous local installation evidence is required for a source switch.");
  let candidates:PackageIdentity[]=[];
  const strategy=nativeMigrationBinding(id.manager);
  if(strategy==="windows-registry"){
    if(binding.toLowerCase()!==id.id.toLowerCase())throw new Error("The Windows uninstall registry identifier does not match the WinGet package ID.");
    candidates=inventory.packages.flatMap(row=>{const key=identityFromRow(id.manager,row);return key&&key.id.toLowerCase()===binding.toLowerCase()?[key]:[];});
  }else if(strategy==="debian"){
    if(binding!==id.id&&binding!==id.id.split(":")[0])throw new Error("The installed Debian package identifier does not match the selected APT package.");
    candidates=inventory.packages.flatMap(row=>{const key=identityFromRow(id.manager,row);return key&&(binding===key.id||binding===key.id.split(":")[0])?[key]:[];});
  }else throw new Error("This manager does not expose a verified mapping from direct installation identifiers; tracking-only migration is unavailable.");
  if(candidates.length!==1||packageIdentityKey(candidates[0])!==packageIdentityKey(id))throw new Error("The installation identifier matches multiple packages or a different installation scope.");
  const version=installedPackageVersion(inventory,id);
  if(!version)throw new Error("The exact installed native package version is unknown.");
  return version;
}
export type MigrationPreview={from:string;to:string;installed:string;replacement:TrackedSource};
export function previewNativeMigration(source:TrackedSource,target:PackageIdentity,oldVersion:string|null|undefined,newVersion:string|null|undefined,catalog:TrackedSource[],inventory:NativeQueryResult):MigrationPreview{
  const identity=packageIdentity(target);
  if(!identity||source.portableDirectory||source.packageIdentity||!source.appIdentifier)throw new Error("Only detected non-portable direct installations can switch to an existing native package.");
  const confirmedVersion=migrationTargetVersion(source,identity,inventory);
  if(!oldVersion||!newVersion||oldVersion!==newVersion||confirmedVersion!==newVersion)throw new Error("Both installations must have the same independently detected exact version. Reinstall and incompatible-version migrations are not supported.");
  const url=packageUrl(identity);
  if(catalog.some(row=>row.id!==source.id&&row.packageIdentity&&packageIdentityKey(row.packageIdentity)===packageIdentityKey(identity)))throw new Error("This native package is already tracked. No entries were merged.");
  const replacement:TrackedSource={id:source.id,repo:identity.manager+"/"+identity.id,url,packageIdentity:identity,
    version:"",assetName:"",assetUrl:"",checkedAt:"",error:"",lastKnownInstalledVersion:newVersion,installedVersionSource:"detected",
    addedAt:source.addedAt,ignoredUntil:source.ignoredUntil,ignoreIndefinitely:source.ignoreIndefinitely};
  return {from:source.url,to:url,installed:newVersion,replacement};
}
