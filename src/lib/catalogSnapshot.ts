import type {TrackedSource} from "./catalog.ts";

/** Compare persisted JSON rather than reference identity or key insertion order.
 * Undefined optional fields are omitted just as in settings.json. */
function stable(value:unknown):string|undefined{
 return JSON.stringify(value,(_key,v:unknown)=>{
  if(v&&typeof v==="object"&&!Array.isArray(v)){
   const row=v as Record<string,unknown>;
   return Object.fromEntries(Object.keys(row).sort().map(key=>[key,row[key]===null?undefined:row[key]]));
  }
  return v;
 });
}
function byId(rows:readonly TrackedSource[]):Map<string,TrackedSource>{
 const result=new Map<string,TrackedSource>();
 for(const row of rows){
  if(result.has(row.id))throw Error("Duplicate source ID in catalog snapshot.");
  result.set(row.id,row);
 }
 return result;
}

/** A page's debounced observation/policy save is not a catalog add/remove.
 * Keep the current persisted membership/order, apply only changed rows whose
 * baseline is still current, and reject conflicting changes atomically. */
export function mergeCatalogSnapshot(base:readonly TrackedSource[],proposed:readonly TrackedSource[],current:readonly TrackedSource[]):TrackedSource[]{
 const before=byId(base),next=byId(proposed),saved=byId(current);
 const replacements=new Map<string,TrackedSource>();
 for(const [id,row] of next){
  const old=before.get(id);
  if(!old)continue;
  const previous=stable(old),candidate=stable(row);
  if(previous===candidate)continue;
  const latest=saved.get(id);
  if(!latest)throw Error("Catalog source was removed during a pending save.");
  const committed=stable(latest);
  if(committed===candidate)continue;
  if(committed!==previous)throw Error("Catalog source changed during a pending save.");
  replacements.set(id,row);
 }
 return current.map(row=>replacements.get(row.id)??row);
}

export function snapshotCatalog(rows:readonly TrackedSource[]):TrackedSource[]{
 return JSON.parse(JSON.stringify(rows)) as TrackedSource[];
}

/** Advance only the page's acknowledged rows. A concurrent change preserved
 * by mergeCatalogSnapshot must never become the baseline of a stale page. */
export function advanceCatalogBaseline(base:readonly TrackedSource[],proposed:readonly TrackedSource[]):TrackedSource[]{
 const next=byId(proposed);
 return snapshotCatalog(base.map(row=>next.get(row.id)??row));
}
