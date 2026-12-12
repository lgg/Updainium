type ScopeRow={id:string;privateProvider?:string;privateCatalogOrigin?:true};
const sameScope=(left:ScopeRow,right:ScopeRow)=>left.privateProvider===right.privateProvider&&left.privateCatalogOrigin===right.privateCatalogOrigin;
/** Matching identity does not authorize changing its release credential or
 * private-feed provenance. Conflicting rows are reported without modification. */
export function mergeReviewedCatalog<T extends ScopeRow>(current:readonly T[],incoming:readonly T[],keyOf:(row:T)=>string){
 const keys=new Map<string,T[]>(),ids=new Set(current.map(row=>row.id));
 for(const row of current){
  try{const key=keyOf(row);const rows=keys.get(key)??[];rows.push(row);keys.set(key,rows);}
  catch{/* Existing invalid legacy identities cannot match a new reviewed row. */}
 }
 const added:T[]=[];let skipped=0,conflicts=0;
 for(const row of incoming){
  const key=keyOf(row),existing=keys.get(key);
  if(existing){
   if(existing.length===1&&sameScope(existing[0],row))skipped++;
   else conflicts++;
   continue;
  }
  if(ids.has(row.id))throw Error("Duplicate local source ID.");
  ids.add(row.id);keys.set(key,[row]);added.push(row);
 }
 if(current.length+added.length>1000)throw Error("The catalog limit of 1000 applications has been reached.");
 return {sources:[...current,...added],added:added.length,skipped,conflicts};
}
