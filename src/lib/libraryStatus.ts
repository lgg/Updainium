import {validVersionIdentity} from "./versionIdentity.ts";
export type DirectStatusInput = {
  installed: string | null | undefined;
  manual: boolean;
  bound: boolean;
  checking: boolean;
  failed: boolean;
  releaseKnown: boolean;
  blocked: boolean;
  repair: boolean;
  update: boolean;
  current: boolean;
};

export function directStatus(input: DirectStatusInput): string {
  if (input.checking) return "sourceStatus.checking";
  if (input.failed) return "sourceStatus.installationUnknown";
  if (input.repair) return "portable.repairHint";
  if (input.manual) return "sourceStatus.manualVersion";
  if (input.bound && input.installed === null) return "sourceStatus.notInstalled";
  if (!input.bound || typeof input.installed !== "string" || !input.installed.trim())
    return "sourceStatus.installationUnknown";
  if (!input.releaseKnown) return "sourceStatus.installedReleaseUnknown";
  if (input.blocked) return "detail.releaseBlocked";
  if (input.update) return "sourceStatus.updateAvailable";
  if (input.current) return "sourceStatus.upToDate";
  return "sourceStatus.installedVersionReview";
}

export function confirmedAbsent(input: {installed:string|null|undefined; bound:boolean; checking:boolean; failed:boolean; manual:boolean; complete:boolean}): boolean {
  return input.bound && input.complete && !input.checking && !input.failed && !input.manual && input.installed === null;
}

export function cardActivation(key: string, targetIsCard: boolean, repeat: boolean): boolean {
  return targetIsCard && !repeat && (key === "Enter" || key === " ");
}

export function nativePresenceLabel(enabled:boolean,installed:string|null|undefined,complete:boolean,checking:boolean):string {
  if(!enabled)return "nativeManagers.disabled";
  if(checking)return "sourceStatus.checking";
  if(!complete||installed===undefined||typeof installed==="string"&&!installed.trim())return "nativeManagers.unknownInstalled";
  return installed===null?"sourceStatus.notInstalled":"nativeManagers.installedConfirmed";
}

export function versionEvidenceLabel(input:{manual:boolean;observed:string|null|undefined;checking:boolean;failed:boolean;complete:boolean}):string{
  if(input.manual)return "cards.manuallySet";
  if(input.checking||input.failed||!input.complete||input.observed===undefined)return "cards.lastKnown";
  return "detail.installedVersion";
}

export type PrimaryAction = "download"|"install"|"update"|"repair"|"review"|"current"|"unknown"|"blocked";
export function primaryAction(input:{allowed:boolean;trackingOnly:boolean;blocked:boolean;bound:boolean;observed:string|null|undefined;uncertain:boolean;repair:boolean;update:boolean;review:boolean}):PrimaryAction{
  if(!input.allowed||input.blocked)return "blocked";
  if(input.trackingOnly)return "download";
  if(input.uncertain||input.bound&&input.observed===undefined)return "unknown";
  if(input.repair)return "repair";
  if(input.bound&&input.observed===null)return "install";
  if(input.review)return "review";
  if(input.update)return "update";
  if(typeof input.observed==="string"&&input.observed.trim())return "current";
  return input.bound?"unknown":"install";
}

export function observedOperationVersion(input:{bound:boolean;observed:string|null|undefined;uncertain:boolean}):string|null|undefined{
  if(!input.bound||input.uncertain)return undefined;
  if(input.observed===null)return null;
  return validVersionIdentity(input.observed)?input.observed:undefined;
}

/** A batch confirmation authorizes one action, not a later change of intent. */
export function reviewedPrimaryAction(reviewed:PrimaryAction|undefined,current:PrimaryAction,repairEligible:boolean):boolean{
 return reviewed===current&&(["download","install","update","review"].includes(current)||current==="repair"&&repairEligible);
}
