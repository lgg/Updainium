import type {TrackedSource} from "./catalog.ts";
import {packageIdentity,packageUrl,packageIdentityKey,type PackageIdentity} from "./packageIdentity.ts";

export type MigrationPreview={from:string;to:string;installed:string;replacement:TrackedSource};
export function previewNativeMigration(source:TrackedSource,target:PackageIdentity,oldVersion:string|null|undefined,newVersion:string|null|undefined,catalog:TrackedSource[]):MigrationPreview{
  const identity=packageIdentity(target);
  if(!identity||source.portableDirectory||source.packageIdentity||!source.appIdentifier)throw new Error("Only detected non-portable direct installations can switch to an existing native package.");
  if(!oldVersion||!newVersion||oldVersion!==newVersion)throw new Error("Both installations must have the same independently detected exact version. Reinstall and incompatible-version migrations are not supported.");
  const url=packageUrl(identity);
  if(catalog.some(row=>row.id!==source.id&&row.packageIdentity&&packageIdentityKey(row.packageIdentity)===packageIdentityKey(identity)))throw new Error("This native package is already tracked. No entries were merged.");
  const replacement:TrackedSource={id:source.id,repo:identity.manager+"/"+identity.id,url,packageIdentity:identity,
    version:"",assetName:"",assetUrl:"",checkedAt:"",error:"",lastKnownInstalledVersion:newVersion,installedVersionSource:"detected",
    addedAt:source.addedAt,ignoredUntil:source.ignoredUntil,ignoreIndefinitely:source.ignoreIndefinitely};
  return {from:source.url,to:url,installed:newVersion,replacement};
}
