import type {NativeQueryResult,PackageIdentity} from "./packageIdentity.ts";

export function rpmRepositoryValid(value:unknown):value is string{
  return typeof value==="string"&&value.trim()===value&&/^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(value);
}

/** Keep the RPM database slot independent from a locally reviewed repository.
 * A foreign or unknown origin must not be interpreted as absence. */
export function rpmRepositoryObservation(result:NativeQueryResult,identity:PackageIdentity,repository:string,updates:boolean):NativeQueryResult{
  if(result.manager!=="dnf"||identity.manager!=="dnf"||identity.source!=="rpm"||identity.scope!=="system"||identity.variant!==undefined||!rpmRepositoryValid(repository))throw Error("Invalid RPM repository observation.");
  const matched=result.packages.filter(row=>row.id===identity.id);
  if(matched.some(row=>row.source!=="rpm"||row.scope!=="system"||row.variant!=null))throw Error("RPM package identity or scope conflicts with the selected slot.");
  if(!updates&&matched.length&&(matched.length!==1||matched[0].repository!==repository))throw Error("Installed RPM repository is unknown or differs from the selected repository.");
  if(updates&&matched.some(row=>!rpmRepositoryValid(row.repository)))throw Error("RPM candidate repository is unknown.");
  const packages=matched.filter(row=>!updates||row.repository===repository);
  if(packages.length>1)throw Error("More than one RPM version matches the selected repository.");
  return {...result,packages,truncated:result.truncated||updates&&!packages.length};
}
