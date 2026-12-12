export type ExistingInstallation={path:string;identifier?:string|null;version?:string|null;kind:string;reason?:string|null};

/** A tracking-only link records reviewed evidence, not ownership of a selected path. */
export function sameInstallationReview(before:ExistingInstallation,after:ExistingInstallation):boolean{
 return before.path===after.path&&before.kind===after.kind&&(before.identifier??null)===(after.identifier??null)&&(before.version??null)===(after.version??null)&&(before.reason??null)===(after.reason??null);
}
export function reviewedInstalledVersion(preview:ExistingInstallation,manual:string):string{
 return preview.version??manual.trim();
}
