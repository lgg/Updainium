export type AdoptionPreview={directory:string;version:string;ownedCount:number;extraCount:number;ownedSample:string[];extraSample:string[];executables:string[];revision:string};
export type PortableDiscovery={candidates:{directory:string;executable:string}[];visited:number;complete:boolean;cancelled:boolean;reason?:string|null};

import {managedReviewKey,type ManagedSourceBinding} from "./managedReview.ts";
export type ImportPreview={originalPath:string;directory:string;version:string;assetExtension:string;executable?:string|null;ownedCount:number;extraCount:number;ownedSample:string[];extraSample:string[];revision:string};
type ReleaseBinding=ManagedSourceBinding & {assetName:string;assetUrl:string;version:string;downloadPath?:string;sha256?:string;hashVerified?:boolean;releaseCheckSucceeded?:boolean;verificationStatus?:string;releaseTag?:string;pinnedVersion?:string;skippedVersions?:string[];skippedVersion?:string;privateProvider?:unknown};
export function releaseReviewKey(source:ReleaseBinding,target:string):string{
 return JSON.stringify([managedReviewKey(source,target),source.version,source.releaseTag??null,source.privateProvider??null,source.pinnedVersion??null,source.skippedVersions??[],source.skippedVersion??null,source.assetName,source.assetUrl,source.downloadPath??null,source.sha256??null,source.hashVerified===true,source.releaseCheckSucceeded===true,source.verificationStatus??null]);
}
export function verifiedImportFormat(source:ReleaseBinding,platform:string):string|null{
 if(source.updateAuthority!==undefined||!source.trackingOnly||source.packageIdentity||source.portableDirectory||source.appIdentifier||!source.downloadPath||!source.hashVerified||!source.releaseCheckSucceeded||source.verificationStatus==="failed"||!source.version||!source.assetUrl||!source.sha256||!/^[a-f0-9]{64}$/i.test(source.sha256))return null;
 const identity=source.releaseTag||source.version;
 if((source.pinnedVersion&&source.pinnedVersion!==identity)||source.skippedVersions?.includes(identity)||source.skippedVersion===identity)return null;
 const name=source.assetName.toLowerCase();
 const formats=platform==="linux"?[".appimage",".tar.gz",".zip"]:platform==="macos"?[".dmg",".zip"]:platform==="windows"?[".zip",".exe"]:[];
 return formats.find(ext=>name.endsWith(ext))??null;
}
export function validImportLaunch(format:string,launch:string):boolean{
 if(format===".appimage")return launch==="";
 if(![".zip",".tar.gz",".dmg"].includes(format))return false;
 return launch.length>0&&launch.length<=4096&&launch===launch.trim()&&!/[\\\x00-\x1f\x7f-\x9f]/.test(launch)&&launch.split("/").length<=128&&launch.split("/").every(part=>part!==""&&part!=="."&&part!==".."&&!part.toLowerCase().startsWith(".updainium-"));
}
